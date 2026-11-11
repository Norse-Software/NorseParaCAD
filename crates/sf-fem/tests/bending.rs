//! Convergence against beam theory and the stress concentration at a hole. The analytic values
//! are worked out here; run with `--nocapture` to see the convergence tables.
#![allow(clippy::unwrap_used, clippy::expect_used)]
// 3.14 in the series fit below is its own coefficient, not pi.
#![allow(clippy::approx_constant)]

mod common;

use common::HolePlate;
use sf_fem::mesh::{TetMesh, box_tets};
use sf_fem::{Material, Problem, Solution};

// Cantilever: steel bar 200 long, 20 high (y, the load direction) and 10 wide (z), clamped at
// x = 0, 100 N downwards spread evenly over the end face x = 200.
const L: f64 = 200.0;
const H: f64 = 20.0;
const B: f64 = 10.0;
const F: f64 = 100.0;
const E: f64 = 210_000.0;
const NU: f64 = 0.3;

/// Timoshenko tip deflection: bending `F L^3 / (3 E I)` plus shear `F L / (kappa G A)` with
/// `kappa = 5/6` for a rectangle.
fn timoshenko_tip() -> f64 {
    let i = B * H.powi(3) / 12.0;
    let g = E / (2.0 * (1.0 + NU));
    let a = B * H;
    F * L.powi(3) / (3.0 * E * i) + F * L / (5.0 / 6.0 * g * a)
}

fn cantilever(mesh: &TetMesh) -> Solution<'_> {
    let mut p = Problem::new(mesh, Material::new(E, NU).unwrap());
    p.fix(&mesh.nodes_where(|q| q[0].abs() < 1e-9), [true, true, true])
        .unwrap();
    let end = mesh.faces_where(|c, n| (c[0] - L).abs() < 1e-9 && n[0] > 0.99);
    p.add_traction(&end, [0.0, -F / (B * H), 0.0]).unwrap();
    p.solve().unwrap()
}

/// Mean downward displacement of the nodes on the end face.
fn tip_deflection(s: &Solution<'_>) -> f64 {
    let mesh = s.mesh();
    let end = mesh.nodes_where(|q| (q[0] - L).abs() < 1e-9);
    -end.iter().map(|&n| s.displacement[n][1]).sum::<f64>() / end.len() as f64
}

/// Mean nodal sigma_xx on the top edge (y = H) of the cross-section at `x`.
fn top_stress(s: &Solution<'_>, x: f64) -> f64 {
    let mesh = s.mesh();
    let nodal = s.nodal_stresses().unwrap();
    let top = mesh.nodes_where(|q| (q[0] - x).abs() < 1e-9 && (q[1] - H).abs() < 1e-9);
    assert!(!top.is_empty());
    top.iter().map(|&n| nodal[n].0[0]).sum::<f64>() / top.len() as f64
}

#[test]
fn cantilever_t10_converges_to_timoshenko_and_t4_locks() {
    let exact = timoshenko_tip();
    let i = B * H.powi(3) / 12.0;
    // beam theory at mid-span: M = F (L - x), sigma = M c / I with c = H / 2
    let mid_exact = F * (L - L / 2.0) * (H / 2.0) / i;
    // at the clamp: 6 F L / (b h^2)
    let clamp_exact = 6.0 * F * L / (B * H * H);
    println!(
        "Timoshenko tip deflection {exact:.6} mm; sigma at mid-span {mid_exact:.4} MPa; at the clamp {clamp_exact:.4} MPa"
    );
    println!(
        "mesh (boxes)   kind  nodes  tip (mm)   error    sigma L/2 (MPa) error   sigma clamp (MPa)"
    );
    let mut errors = Vec::new();
    let mut clamps = Vec::new();
    for (nx, ny, nz) in [(10, 2, 1), (20, 4, 2), (40, 8, 4)] {
        let mesh = box_tets(L, H, B, nx, ny, nz).unwrap().to_t10();
        let s = cantilever(&mesh);
        let tip = tip_deflection(&s);
        let mid = top_stress(&s, L / 2.0);
        let clamp = top_stress(&s, 0.0);
        let e_tip = (tip - exact) / exact;
        let e_mid = (mid - mid_exact) / mid_exact;
        println!(
            "{nx:>3}x{ny:>2}x{nz:<2}      T10  {:>6}  {tip:.6}  {:+.3} %  {mid:.4}        {:+.3} %  {clamp:.3}",
            mesh.nodes.len(),
            100.0 * e_tip,
            100.0 * e_mid
        );
        errors.push((e_tip.abs(), e_mid.abs()));
        clamps.push(clamp);
        // reactions balance the load
        let (load, reaction) = s.load_and_reaction_totals();
        assert!((load[1] + F).abs() < 1e-9 && (reaction[1] - F).abs() < 1e-7);
    }
    // Measured (T10, mean deflection of the end face; nodal sigma_xx on the top edge at x = L/2):
    //   10x2x1:   315 nodes, tip -1.56 %, sigma +1.52 %
    //   20x4x2:  1845 nodes, tip -0.81 %, sigma +0.42 %
    //   40x8x4: 12393 nodes, tip -0.56 %, sigma +0.11 %
    // The tip stays a little below Timoshenko: the clamped face also stops the sideways
    // (Poisson) contraction, which beam theory does not have; that stiffens the root slightly.
    // The error falls with each refinement, and the finest mesh is within 1 % (deflection) and
    // 3 % (stress at mid-span).
    assert!(
        errors[1].0 < errors[0].0 && errors[2].0 < errors[1].0,
        "{errors:?}"
    );
    assert!(errors[2].0 < 0.01, "{errors:?}");
    assert!(errors[2].1 < 0.03, "{errors:?}");
    // At the clamp the solid is held in all three directions, so it cannot contract sideways
    // (Poisson) there as a beam would: the stress at the clamp's top edge is singular and grows
    // as the mesh is refined (measured 32.0, 32.7, 35.1 MPa against 30 from beam theory). It is
    // not compared with 6 F L / (b h^2) to a tolerance; only that it lies above it and grows.
    assert!(clamps.iter().all(|&c| c > clamp_exact), "{clamps:?}");
    assert!(clamps[1] > clamps[0] && clamps[2] > clamps[1], "{clamps:?}");

    // T4 on the same (middle) mesh: far too stiff
    let t4 = box_tets(L, H, B, 20, 4, 2).unwrap();
    let t10 = t4.to_t10();
    let d4 = tip_deflection(&cantilever(&t4));
    let d10 = tip_deflection(&cantilever(&t10));
    println!(
        "T4 on 20x4x2: tip {d4:.6} mm = {:.1} % of Timoshenko (T10 on the same mesh {:.1} %)",
        100.0 * d4 / exact,
        100.0 * d10 / exact
    );
    assert!(d4 < d10 && d4 < exact, "T4 {d4} T10 {d10} exact {exact}");
    assert!(d4 < 0.8 * exact, "T4 should lock visibly: {d4} vs {exact}");
}

/// Peterson / Heywood: stress concentration of a central hole in a strip under tension,
/// referred to the net section: `Kt = 3.0 - 3.14 (d/W) + 3.667 (d/W)^2 - 1.527 (d/W)^3`.
fn kt_net(d_over_w: f64) -> f64 {
    3.0 - 3.14 * d_over_w + 3.667 * d_over_w.powi(2) - 1.527 * d_over_w.powi(3)
}

#[test]
fn plate_with_a_hole_approaches_the_stress_concentration_factor() {
    // plate 200 long (x, the load direction), W = 100 wide (y), 1 thick; hole d = 10 (d/W = 0.1)
    let (a, s, half_l, half_t) = (5.0, 50.0, 100.0, 0.5);
    let sigma = 10.0; // remote tension on the end x = 200 / 2
    let w = 2.0 * s;
    let d = 2.0 * a;
    let sigma_net = sigma * w / (w - d);
    let target = kt_net(d / w);
    println!(
        "d/W = {:.2}: Kt_net (Peterson) = {target:.4}; Kt_gross = {:.4}",
        d / w,
        target * w / (w - d)
    );
    println!("n_arc n_radial  nodes   sigma_max (MPa)  Kt_net  error");
    let mut errors = Vec::new();
    for (n_arc, n_radial, n_x) in [(4, 6, 3), (8, 12, 6), (16, 24, 10)] {
        let plate = HolePlate {
            a,
            s,
            half_length: half_l,
            half_thickness: half_t,
            n_arc,
            n_radial,
            n_x,
            n_z: 1,
            ratio: 1.25f64.powf(12.0 / n_radial as f64),
        };
        let mut mesh = plate.mesh().to_t10();
        plate.snap_to_hole(&mut mesh);
        let mut p = Problem::new(&mesh, Material::new(E, NU).unwrap());
        // symmetry planes x = 0, y = 0, z = 0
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
        let end = mesh.faces_where(|c, n| (c[0] - half_l).abs() < 1e-9 && n[0] > 0.99);
        p.add_traction(&end, [sigma, 0.0, 0.0]).unwrap();
        let sol = p.solve().unwrap();
        let nodal = sol.nodal_stresses().unwrap();
        // the top of the hole: x = 0, y = a
        let at = mesh.nodes_where(|q| q[0].abs() < 1e-9 && (q[1] - a).abs() < 1e-9);
        let sigma_max = at.iter().map(|&n| nodal[n].0[0]).sum::<f64>() / at.len() as f64;
        let kt = sigma_max / sigma_net;
        let err = (kt - target) / target;
        println!(
            "{n_arc:>5} {n_radial:>8} {:>6}  {sigma_max:>10.4}       {kt:.4}  {:+.2} %",
            mesh.nodes.len(),
            100.0 * err
        );
        errors.push(err.abs());
        // the largest von Mises stress is at the hole
        let vm = sol.nodal_von_mises().unwrap();
        let (n_max, _) = vm
            .iter()
            .enumerate()
            .fold((0, 0.0), |m, (n, &v)| if v > m.1 { (n, v) } else { m });
        let q = mesh.nodes[n_max];
        assert!(
            (q[0] * q[0] + q[1] * q[1]).sqrt() < a + 1e-6,
            "max von Mises at {q:?}"
        );
    }
    // measured: +0.69 %, +0.52 %, +0.45 % (the remaining offset is the accuracy of the series
    // fit and the plate's finite length, 2 W)
    assert!(errors[1] < errors[0] && errors[2] < errors[1], "{errors:?}");
    assert!(errors[2] < 0.05, "{errors:?}");
}
