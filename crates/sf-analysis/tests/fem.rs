#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The finite element analysis behind `analysis.check` (F17.5 phase B), against hand
//! calculations written here:
//!
//! * a cantilever 200 x 20 x 10 mm of S235 with 100 N down at its tip: `delta = F L^3 / (3 E I)`
//!   = 0.762 mm (Euler-Bernoulli), 0.7635 mm with shear (Timoshenko), `sigma = 6 F (L - x) / (b
//!   h^2)` (60 MPa at the clamp, 30 MPa at mid-span);
//! * the same beam clamped at both ends with 400 N on a small pad in the middle:
//!   `sigma = F L / 8 * c / I` = 30 MPa, `delta = F L^3 / (192 E I)` = 0.0476 mm, 0.0491 mm with
//!   shear;
//! * a plate 200 x 100 x 5 with a hole of 10 (d/W = 0.1) pulled at one end: Peterson/Heywood
//!   `Kt_net = 3.0 - 3.14 (d/W) + 3.667 (d/W)^2 - 1.527 (d/W)^3` = 2.7211 (gross 3.02);
//! * mesh refinement of the cantilever (element size 10, 5, 2.5 mm).
//!
//! The tests that mesh skip (and say `SKIPPED`) when the mesher library is not there;
//! `SF_NETGEN_REQUIRE=1` makes that a failure.

mod common;

use common::*;
use serde_json::{Value, json};
use sf_analysis::fem::{MesherPlaces, NodeCap};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;
const YIELD: f64 = 235.0;

/// The mesher can be loaded (else the test is skipped, or fails with SF_NETGEN_REQUIRE=1).
fn mesher() -> bool {
    match sf_netgen::Mesher::load() {
        Ok(_) => true,
        Err(e) => {
            assert!(
                std::env::var("SF_NETGEN_REQUIRE").as_deref() != Ok("1"),
                "the mesher is required: {e}"
            );
            eprintln!("SKIPPED: {e}");
            false
        }
    }
}

/// The von Mises stress (from the colour map's safety factor, yield 235 MPa) at the surface
/// points that pass `keep`, with the points.
fn surface_stress(r: &Value, keep: impl Fn([f64; 3]) -> bool) -> Vec<([f64; 3], f64)> {
    let o = &r["overlay"];
    o["positions"]
        .as_array()
        .unwrap()
        .iter()
        .zip(o["safety"].as_array().unwrap())
        .filter_map(|(p, n)| {
            let p = [f(&p[0]), f(&p[1]), f(&p[2])];
            keep(p).then(|| (p, n.as_f64().map_or(0.0, |n| YIELD / n)))
        })
        .collect()
}

fn mean(v: &[([f64; 3], f64)]) -> f64 {
    assert!(!v.is_empty(), "no points there");
    v.iter().map(|x| x.1).sum::<f64>() / v.len() as f64
}

/// The cantilever 200 x 20 x 10 of S235, held at x = 0, 100 N down on the end face at x = 200.
fn cantilever(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.bar(200.0, 20.0, 10.0);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 5.0], "fixed");
    rig.force([200.0, 10.0, 5.0], 100.0, [0.0, 0.0, -1.0]);
    rig
}

fn fem(rig: &mut Rig) -> Value {
    rig.ok("analysis.check", json!({"method": "fem", "overlay": true}))
}

/// I = b h^3 / 12 for 20 x 10 bent about y.
fn i_weak() -> f64 {
    20.0 * 10f64.powi(3) / 12.0
}

/// Timoshenko tip deflection of the cantilever: F L^3 / (3 E I) + F L / (kappa G A).
fn timoshenko_tip(force: f64, l: f64) -> f64 {
    let g = E / (2.0 * (1.0 + NU));
    force * l.powi(3) / (3.0 * E * i_weak()) + force * l / (5.0 / 6.0 * g * 200.0)
}

#[test]
fn the_cantilever_by_finite_elements_matches_the_hand_calculation() {
    if !mesher() {
        return;
    }
    let mut rig = cantilever("fem-cantilever");
    let r = fem(&mut rig);
    assert_eq!(r["method"], "fem");
    assert_eq!(r["disclaimer"], "Indicative result, not a certification");
    let fe = &r["fem"];
    assert!(fe["element"].as_str().unwrap().starts_with("T10"));
    // the size rule: the smaller of the diagonal / 20 (10.06) and the thinnest wall (10)
    assert!((f(&fe["maxh_mm"]) - 10.0).abs() < 1e-6, "{fe}");
    assert!(f(&fe["nodes"]) < 100_000.0);
    assert!(f(&fe["volume_error"]).abs() < 1e-6);
    // every support and load found on the mesh, all of its face
    for x in fe["faces"].as_array().unwrap() {
        assert!(near(f(&x["area_mm2"]), 200.0, 1e-6), "{x}");
    }
    // the reaction balances the load
    assert!(near(f(&fe["reaction_total_n"][2]), 100.0, 1e-6));
    // deflection: Euler-Bernoulli 0.762 mm, Timoshenko 0.7635 mm
    let euler = 100.0 * 200f64.powi(3) / (3.0 * E * i_weak());
    assert!((euler - 0.762).abs() < 1e-3);
    let tim = timoshenko_tip(100.0, 200.0);
    let delta = f(&r["max_deflection"]["mm"]);
    eprintln!(
        "cantilever: tip {delta:.5} mm (Euler {euler:.5}, Timoshenko {tim:.5}), peak {} MPa, away {} MPa at x = {}, {} nodes",
        fe["max_von_mises_mpa"],
        fe["max_von_mises_away_from_held_mpa"],
        fe["max_von_mises_away_from_held_at"][0],
        fe["nodes"]
    );
    assert!(near(delta, tim, 0.015), "{delta} against {tim}");
    assert!(near(delta, euler, 0.015), "{delta} against {euler}");
    assert!(f(&r["max_deflection"]["location"][0]) > 199.0);
    assert!(near(f(&fe["max_displacement_mm"]), delta, 1e-12));
    // bending stress at mid-span, top and bottom: M c / I = 30 MPa
    for z in [0.0, 10.0] {
        let at = surface_stress(&r, |p| {
            (p[0] - 100.0).abs() < 6.0 && (p[2] - z).abs() < 1e-3
        });
        for (p, s) in &at {
            let want = 6.0 * 100.0 * (200.0 - p[0]) / (20.0 * 100.0);
            assert!(near(*s, want, 0.03), "{s} at {p:?} against {want}");
        }
    }
    // the largest stress is at the clamp (60 MPa by beam theory, singular in 3D): said so
    let peak = f(&fe["max_von_mises_mpa"]);
    assert!((58.0..95.0).contains(&peak), "{peak}");
    assert!(f(&fe["max_von_mises_at"][0]) < 10.5);
    assert!(
        r["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("at a held face")),
        "{}",
        r["warnings"]
    );
    // away from the clamp the largest is beam theory's at its place
    let away = f(&fe["max_von_mises_away_from_held_mpa"]);
    let x = f(&fe["max_von_mises_away_from_held_at"][0]);
    let want = 6.0 * 100.0 * (200.0 - x) / (20.0 * 100.0);
    assert!(near(away, want, 0.04), "{away} at x = {x} against {want}");
    // the safety factor is yield over the largest von Mises stress, the status from it
    assert!(near(f(&r["min_safety"]), YIELD / peak, 1e-9));
    assert_eq!(r["status"], sf_analysis::status_of(YIELD / peak));
    assert_eq!(r["weakest"]["kind"], "von_mises");
    // the colour map is the mesh's surface, wound outwards (normals away from the middle)
    let o = &r["overlay"];
    let pos: Vec<[f64; 3]> = o["positions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [f(&p[0]), f(&p[1]), f(&p[2])])
        .collect();
    assert_eq!(pos.len(), o["safety"].as_array().unwrap().len());
    let mut area = 0.0;
    for t in o["triangles"].as_array().unwrap() {
        let [a, b, c] = [0, 1, 2].map(|k| pos[t[k].as_u64().unwrap() as usize]);
        let (u, v) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let m = [
            (a[0] + b[0] + c[0]) / 3.0 - 100.0,
            (a[1] + b[1] + c[1]) / 3.0 - 10.0,
            (a[2] + b[2] + c[2]) / 3.0 - 5.0,
        ];
        assert!(n[0] * m[0] + n[1] * m[1] + n[2] * m[2] > 0.0, "turned in");
        area += 0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    }
    // 2 (200 x 20 + 200 x 10 + 20 x 10)
    assert!(near(area, 12_400.0, 1e-3), "{area}");
    // the same setup by the beam check: 60 MPa and 0.762 mm
    let b = rig.ok("analysis.check", json!({"method": "beam"}));
    assert_eq!(b["method"], "beam");
    assert!(near(f(&b["beam"]["max_sigma_mpa"]), 60.0, 0.01));
    assert!(near(f(&b["max_deflection"]["mm"]), 0.762, 0.01));
}

#[test]
fn refining_the_mesh_converges() {
    if !mesher() {
        return;
    }
    let mut rig = cantilever("fem-converge");
    let tim = timoshenko_tip(100.0, 200.0);
    let mut last: Option<(f64, f64, f64)> = None; // error, energy, nodes
    for h in [10.0, 5.0, 2.5] {
        rig.ok("analysis.set_options", json!({"mesh_size": h}));
        let r = fem(&mut rig);
        assert!((f(&r["fem"]["maxh_mm"]) - h).abs() < 1e-9);
        let err = (f(&r["max_deflection"]["mm"]) - tim) / tim;
        let energy = f(&r["fem"]["strain_energy_nmm"]);
        let nodes = f(&r["fem"]["nodes"]);
        eprintln!(
            "h {h}: tip error {:+.3} %, energy {energy}, {nodes} nodes",
            100.0 * err
        );
        // the work of the load is F delta / 2 = the strain energy
        assert!(near(
            energy,
            0.5 * 100.0 * f(&r["fem"]["max_displacement_mm"]),
            0.01
        ));
        if let Some((e0, w0, n0)) = last {
            assert!(nodes > n0);
            // a displacement method is too stiff and gets softer as it is refined
            assert!(energy > w0, "{energy} after {w0}");
            assert!(err.abs() < e0.abs(), "{err} after {e0}");
        }
        last = Some((err, energy, nodes));
    }
    assert!(last.unwrap().0.abs() < 0.01);
}

#[test]
fn a_beam_clamped_at_both_ends_matches_the_hand_calculation() {
    if !mesher() {
        return;
    }
    let mut rig = Rig::new("fem-clamped");
    rig.bar(200.0, 20.0, 10.0);
    // a pad 2 x 20 x 1 in the middle of the top to put the load on
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 2, "b": 20, "c": 1, "origin": [99, 0, 10]}),
    );
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 5.0], "fixed");
    rig.support([200.0, 10.0, 5.0], "fixed");
    rig.force([100.0, 10.0, 11.0], 400.0, [0.0, 0.0, -1.0]);
    rig.ok("analysis.set_options", json!({"mesh_size": 5}));
    let r = fem(&mut rig);
    let fe = &r["fem"];
    let pad = &fe["faces"][2];
    assert_eq!(pad["id"], "L1");
    assert!(near(f(&pad["area_mm2"]), 40.0, 1e-6), "{pad}");
    // deflection: F L^3 / (192 E I) = 0.0476 mm; with shear + F L / (4 kappa G A) = 0.0491 mm
    let euler = 400.0 * 200f64.powi(3) / (192.0 * E * i_weak());
    assert!((euler - 0.0476).abs() < 1e-4);
    let g = E / (2.0 * (1.0 + NU));
    let tim = euler + 400.0 * 200.0 / (4.0 * 5.0 / 6.0 * g * 200.0);
    let delta = f(&r["max_deflection"]["mm"]);
    eprintln!("clamped: {delta:.5} mm (Euler {euler:.5}, Timoshenko {tim:.5})");
    assert!(near(delta, tim, 0.03), "{delta} against {tim}");
    assert!(delta > euler, "{delta}: shear makes it more than {euler}");
    // the moment is F x / 2 - F L / 8 from the clamp to the middle: the bottom in tension
    // 15 MPa at x = 75 and 125, 24 MPa at x = 90 and 110 (all within 3 %)
    let i = i_weak();
    let sigma = |x: f64| (400.0 * x.min(200.0 - x) / 2.0 - 400.0 * 200.0 / 8.0) * 5.0 / i;
    for x in [75.0, 90.0, 110.0, 125.0] {
        let at = surface_stress(&r, |p| (p[0] - x).abs() < 1.5 && p[2].abs() < 1e-3);
        let got = mean(&at);
        assert!(
            near(got, sigma(x), 0.03),
            "{got} at x = {x} against {}",
            sigma(x)
        );
    }
    // in the middle, F L / 8 c / I = 30 MPa: the load is within one beam depth there, so the
    // bottom carries a little less (about 5 % here; Saint-Venant)
    assert!((sigma(100.0) - 30.0).abs() < 1e-9);
    let mid = mean(&surface_stress(&r, |p| {
        (p[0] - 100.0).abs() < 1.5 && p[2].abs() < 1e-3
    }));
    eprintln!("clamped: bottom in the middle {mid:.3} MPa against 30");
    assert!(near(mid, 30.0, 0.07), "{mid}");
    assert!(mid < 30.0);
    // near the clamps the top is in tension: 24 MPa at x = 10 and 190, 15 MPa at x = 25 and
    // 175 (at the clamp itself, 30 MPa by beam theory, the stress is singular in 3D)
    for x in [10.0, 25.0, 175.0, 190.0] {
        let at = surface_stress(&r, |p| (p[0] - x).abs() < 1.5 && (p[2] - 10.0).abs() < 1e-3);
        let got = mean(&at);
        assert!(
            near(got, -sigma(x), 0.03),
            "{got} at x = {x} against {}",
            -sigma(x)
        );
    }
    // the beam check with clamped ends gives the hand calculation
    rig.ok("analysis.set_options", json!({"two_supports": "clamped"}));
    let b = rig.ok("analysis.check", json!({"method": "beam"}));
    assert!(near(f(&b["beam"]["max_sigma_mpa"]), 30.0, 0.01));
}

#[test]
fn a_plate_with_a_hole_has_a_stress_concentration_of_about_three() {
    if !mesher() {
        return;
    }
    let mut rig = Rig::new("fem-hole");
    rig.bar(200.0, 100.0, 5.0);
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 5, "origin": [100, 50, 0], "operation": "cut"}),
    );
    rig.material("Steel S235");
    rig.support([0.0, 50.0, 2.5], "fixed");
    rig.force([200.0, 50.0, 2.5], 4500.0, [1.0, 0.0, 0.0]);
    let r = fem(&mut rig);
    let fe = &r["fem"];
    // the hole is meshed finer: r / 5 = 1 mm there, 5 mm (the plate's thickness) elsewhere
    assert!((f(&fe["maxh_mm"]) - 5.0).abs() < 1e-6, "{fe}");
    // the volume of the solid (with its round hole) and of the curved mesh agree
    let solid = 200.0 * 100.0 * 5.0 - std::f64::consts::PI * 25.0 * 5.0;
    assert!(near(f(&fe["solid_volume_mm3"]), solid, 1e-9));
    assert!(f(&fe["volume_error"]).abs() < 0.001);
    // nominal stress on the net section (100 - 10) x 5: 10 MPa; gross 200 x ... 9 MPa
    let d_w: f64 = 0.1;
    #[allow(clippy::approx_constant)] // the series' coefficient 3.14, not pi
    let kt_net = 3.0 - 3.14 * d_w + 3.667 * d_w.powi(2) - 1.527 * d_w.powi(3);
    assert!((kt_net - 2.7211).abs() < 1e-4);
    let peak = surface_stress(&r, |p| {
        ((p[0] - 100.0).powi(2) + (p[1] - 50.0).powi(2)).sqrt() < 5.2
    })
    .iter()
    .map(|x| x.1)
    .fold(0.0, f64::max);
    let kt = peak / 10.0;
    eprintln!(
        "Kt net {kt:.4} (formula {kt_net:.4}), gross {:.3}",
        peak / 9.0
    );
    // the largest nodal value through the thickness is 1.5 to 3 % above the 2D (thickness
    // average) formula (docs/ANALYSIS.md, F17.4)
    assert!(near(kt, kt_net, 0.04), "{kt}");
    assert!(kt > kt_net);
    assert!(near(peak / 9.0, 3.0, 0.06), "gross {}", peak / 9.0);
    // the largest stress of the plate is at the hole, and it is the weakest place
    let w = &r["weakest"]["location"];
    assert!(((f(&w[0]) - 100.0).powi(2) + (f(&w[1]) - 50.0).powi(2)).sqrt() < 5.5);
    assert!(near(f(&fe["max_von_mises_mpa"]), peak, 1e-3));
}

#[test]
fn pinned_ends_hold_a_beam_that_is_free_to_turn() {
    if !mesher() {
        return;
    }
    let mut rig = Rig::new("fem-pinned");
    rig.bar(200.0, 20.0, 10.0);
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 2, "b": 20, "c": 1, "origin": [99, 0, 10]}),
    );
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 5.0], "pinned");
    rig.support([200.0, 10.0, 5.0], "pinned");
    rig.force([100.0, 10.0, 11.0], 400.0, [0.0, 0.0, -1.0]);
    rig.ok("analysis.set_options", json!({"mesh_size": 5}));
    let r = fem(&mut rig);
    // simply supported: F L^3 / (48 E I) = 0.1905 mm, with shear + F L / (4 kappa G A)
    let g = E / (2.0 * (1.0 + NU));
    let want = 400.0 * 200f64.powi(3) / (48.0 * E * i_weak())
        + 400.0 * 200.0 / (4.0 * 5.0 / 6.0 * g * 200.0);
    let delta = f(&r["max_deflection"]["mm"]);
    eprintln!("pinned: {delta:.5} mm against {want:.5}");
    assert!(near(delta, want, 0.04), "{delta} against {want}");
    // the bottom at x = 75: M = F x / 2 = 15000 N mm, 45 MPa
    let got = mean(&surface_stress(&r, |p| {
        (p[0] - 75.0).abs() < 1.5 && p[2].abs() < 1e-3
    }));
    eprintln!("pinned: bottom at x = 75: {got:.3} MPa against 45");
    assert!(near(got, 45.0, 0.03), "{got}");
    // one pinned face alone cannot stop the body turning about it
    let mut one = Rig::new("fem-one-pin");
    one.bar(200.0, 20.0, 10.0);
    one.material("Steel S235");
    one.support([0.0, 10.0, 5.0], "pinned");
    one.force([200.0, 10.0, 5.0], 100.0, [0.0, 0.0, -1.0]);
    let (code, message) = one.err("analysis.check", json!({"method": "fem"}));
    assert_eq!(code, "not_held");
    assert!(message.contains("rotation about"), "{message}");
}

#[test]
fn a_couple_a_pressure_and_gravity_act_on_the_mesh_as_on_paper() {
    if !mesher() {
        return;
    }
    let i = i_weak();
    // a couple of 10 000 N mm about -y on the end face: sigma = M c / I = 30 MPa all along,
    // delta = M L^2 / (2 E I) = 0.571 mm (no shear force, no shear deflection)
    let mut rig = Rig::new("fem-couple");
    rig.bar(200.0, 20.0, 10.0);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 5.0], "fixed");
    rig.ok(
        "analysis.add_load",
        json!({"kind": "moment", "face": {"near": [200, 10, 5]}, "vector": [0, 10000, 0]}),
    );
    let r = fem(&mut rig);
    let want = 10_000.0 * 200f64.powi(2) / (2.0 * E * i);
    assert!(
        near(f(&r["max_deflection"]["mm"]), want, 0.02),
        "{}",
        r["max_deflection"]
    );
    let mid = surface_stress(&r, |p| {
        (p[0] - 100.0).abs() < 6.0 && (p[2] - 10.0).abs() < 1e-3
    });
    assert!(near(mean(&mid), 30.0, 0.02), "{}", mean(&mid));
    // the couple adds no force: no reaction force
    let reaction = &r["fem"]["reaction_total_n"];
    for k in 0..3 {
        assert!(f(&reaction[k]).abs() < 1e-6, "{reaction}");
    }
    // a pressure of 0.05 MPa on the top: w = 1 N/mm, delta = w L^4 / (8 E I) = 0.571 mm
    let mut rig = Rig::new("fem-pressure");
    rig.bar(200.0, 20.0, 10.0);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 5.0], "fixed");
    rig.ok(
        "analysis.add_load",
        json!({"kind": "pressure", "face": {"near": [100, 10, 10]}, "pressure": 0.05}),
    );
    let r = fem(&mut rig);
    let want = 200f64.powi(4) / (8.0 * E * i);
    assert!(
        near(f(&r["max_deflection"]["mm"]), want, 0.02),
        "{}",
        r["max_deflection"]
    );
    assert!(near(f(&r["fem"]["reaction_total_n"][2]), 200.0, 1e-6));
    // gravity: w = rho g A = 7.85e-6 kg/mm3 x 9.81 x 200 mm2 = 0.0154 N/mm
    let mut rig = Rig::new("fem-gravity");
    rig.bar(200.0, 20.0, 10.0);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 5.0], "fixed");
    rig.ok("analysis.add_load", json!({"kind": "gravity"}));
    let r = fem(&mut rig);
    let w = 7.85e-6 * 9.81 * 200.0;
    assert!(near(f(&r["fem"]["reaction_total_n"][2]), w * 200.0, 1e-6));
    let want = w * 200f64.powi(4) / (8.0 * E * i);
    assert!(
        near(f(&r["max_deflection"]["mm"]), want, 0.03),
        "{}",
        r["max_deflection"]
    );
}

#[test]
fn auto_takes_the_beam_for_a_slender_body_and_finite_elements_for_a_block() {
    if !mesher() {
        return;
    }
    let mut rig = cantilever("fem-auto");
    let r = rig.check();
    assert_eq!(r["method"], "beam");
    assert_eq!(r["method_asked"], "auto");
    // a short block (30 x 20 x 20): not a beam
    let mut rig = Rig::new("fem-block");
    rig.bar(30.0, 20.0, 20.0);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 10.0], "fixed");
    rig.force([30.0, 10.0, 10.0], 100.0, [0.0, 0.0, -1.0]);
    let r = rig.check();
    assert_eq!(r["method"], "fem");
    assert_eq!(r["method_asked"], "auto");
    // the beam check is kept for comparison, and its warning comes first
    assert_eq!(r["beam"]["slender"], json!(false));
    assert!(r["warnings"][0].as_str().unwrap().contains("not slender"));
    // the method chosen in the setup wins over auto
    rig.ok("analysis.set_options", json!({"method": "beam"}));
    assert_eq!(rig.check()["method"], "beam");
    // and the one asked for in the check over the setup's
    assert_eq!(
        rig.ok("analysis.check", json!({"method": "fem"}))["method"],
        "fem"
    );
}

#[test]
fn the_method_and_the_mesh_size_are_kept_in_the_setup() {
    let mut rig = cantilever("fem-options");
    let v = rig.ok(
        "analysis.set_options",
        json!({"method": "fem", "mesh_size": 4}),
    );
    assert_eq!(v["options"]["method"], "fem");
    assert_eq!(v["options"]["mesh_size"], json!(4.0));
    // auto is the default and is not stored; 0 goes back to the size rule
    let v = rig.ok(
        "analysis.set_options",
        json!({"method": "auto", "mesh_size": 0}),
    );
    assert!(v["options"]["method"].is_null(), "{v}");
    assert!(v["options"]["mesh_size"].is_null(), "{v}");
    for bad in [json!(-1), json!(0.01), json!(5000)] {
        let (code, m) = rig.err("analysis.set_options", json!({"mesh_size": bad}));
        assert_eq!(code, "invalid_input");
        assert!(m.contains("mesh_size"), "{m}");
    }
    let v = rig.run("analysis.set_options", json!({"method": "magic"}));
    assert_eq!(v["ok"], json!(false));
    // undo takes the method back
    rig.ok("analysis.set_options", json!({"method": "beam"}));
    rig.ok("session.undo", json!({}));
    let s = rig.ok("analysis.setup", json!({}));
    assert!(s["options"]["method"].is_null(), "{s}");
}

#[test]
fn without_the_mesher_the_check_says_so_plainly() {
    let empty = scratch("fem-no-mesher");
    let mut rig = cantilever("fem-missing");
    rig.s.ext::<MesherPlaces>().0 = Some(vec![empty.clone()]);
    let (code, message) = rig.err("analysis.check", json!({"method": "fem"}));
    assert_eq!(code, "mesher_unavailable");
    assert!(message.contains("mesher not available"), "{message}");
    assert!(
        message.contains("finite element analysis needs the mesher"),
        "{message}"
    );
    let v = rig.run("analysis.check", json!({"method": "fem"}));
    assert!(v["error"]["hint"].as_str().unwrap().contains("beam"), "{v}");
    // the beam check still works, and auto on a slender body does not need the mesher
    assert_eq!(rig.check()["method"], "beam");
    // auto on a block falls back to the beam check and says why
    let mut rig = Rig::new("fem-missing-block");
    rig.s.ext::<MesherPlaces>().0 = Some(vec![empty]);
    rig.bar(30.0, 20.0, 20.0);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 10.0], "fixed");
    rig.force([30.0, 10.0, 10.0], 100.0, [0.0, 0.0, -1.0]);
    let r = rig.check();
    assert_eq!(r["method"], "beam");
    // not slender and no finite element analysis: no value, not a number
    assert_eq!(r["reliable"], json!(false));
    assert_eq!(r["status"], "no_reliable_value");
    assert!(r["min_safety"].is_null(), "{r}");
    assert!(r["max_deflection"]["mm"].is_null(), "{r}");
    assert!(r.get("overlay").is_none());
    assert!(r["beam"]["max_sigma_mpa"].is_number());
    assert!(
        r["report"][1]
            .as_str()
            .unwrap()
            .starts_with("No reliable value")
    );
    let w: Vec<&str> = r["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        w.iter().any(|x| x.contains("mesher not available")),
        "{w:?}"
    );
    assert!(r["report"].to_string().contains("mesher not available"));
}

#[test]
fn a_mesh_over_the_node_limit_is_refused_with_what_to_do() {
    if !mesher() {
        return;
    }
    let mut rig = cantilever("fem-too-large");
    rig.ok("analysis.set_options", json!({"mesh_size": 0.2}));
    let (code, message) = rig.err("analysis.check", json!({"method": "fem"}));
    assert_eq!(code, "mesh_too_large");
    assert!(message.contains("you gave (0.200 mm)"), "{message}");
    assert!(message.contains("limit of 100000"), "{message}");
    let v = rig.run("analysis.check", json!({"method": "fem"}));
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("mesh_size"),
        "{v}"
    );
    // the window's field is named in the hint
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("Element size (mm)"),
        "{v}"
    );
}

#[test]
fn the_report_of_a_finite_element_check_says_how_it_was_made() {
    if !mesher() {
        return;
    }
    let mut rig = cantilever("fem-report");
    rig.ok("analysis.set_options", json!({"method": "fem"}));
    let rep = rig.ok("analysis.report", json!({"path": "fem-report"}));
    let text = std::fs::read_to_string(rig.dir.join("fem-report.txt")).unwrap();
    assert!(
        text.matches("Indicative result, not a certification")
            .count()
            >= 2,
        "{text}"
    );
    assert!(
        text.contains("Linear static finite element analysis"),
        "{text}"
    );
    assert!(text.contains("von Mises"), "{text}");
    assert!(text.contains("10-node tetrahedra"), "{text}");
    assert!(text.contains("Largest deflection:"), "{text}");
    assert!(!text.contains("sigma = N / A + M c / I"), "{text}");
    let r = rig.ok("analysis.check", json!({}));
    assert_eq!(rep["min_safety"], r["min_safety"]);
    let line = format!(
        "Largest von Mises stress: {:.2} MPa",
        f(&r["fem"]["max_von_mises_mpa"])
    );
    assert!(text.contains(&line), "{line} not in {text}");
    let png = std::fs::read(rig.dir.join("fem-report.png")).unwrap();
    assert!(png.len() > 1000);
}

mod pure {
    use sf_analysis::fem::{couple_forces, faces_on, point_triangle_distance, volume_check};

    #[test]
    fn distance_from_a_point_to_a_triangle() {
        let t = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]];
        let d = |p| point_triangle_distance(p, &t);
        assert!((d([2.0, 2.0, 3.0]) - 3.0).abs() < 1e-12); // above the inside
        assert!((d([-3.0, -4.0, 0.0]) - 5.0).abs() < 1e-12); // past a corner
        assert!((d([5.0, -2.0, 0.0]) - 2.0).abs() < 1e-12); // beside an edge
        assert!((d([6.0, 6.0, 0.0]) - 2f64.sqrt()).abs() < 1e-12); // past the long edge
        assert!((d([12.0, 0.0, 0.0]) - 2.0).abs() < 1e-12);
        assert!((d([0.0, 13.0, 4.0]) - 5.0).abs() < 1e-12);
    }

    #[test]
    fn a_mesh_face_goes_to_the_nearest_face_that_faces_the_same_way() {
        // a top face at z = 10 and a raised pad at z = 11 just beside it, and a side face
        let top = vec![[[0.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 10.0, 10.0]]];
        let pad = vec![[[11.0, 0.0, 11.0], [13.0, 0.0, 11.0], [13.0, 10.0, 11.0]]];
        let side = vec![[[10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [10.0, 10.0, 10.0]]];
        let up = [0.0, 0.0, 1.0];
        let x = [1.0, 0.0, 0.0];
        let faces = [
            ([9.0, 2.0, 10.0], up),               // on the top, 2.2 from the pad: the top
            ([12.0, 1.0, 11.0], up),              // on the pad
            ([10.0, 8.0, 6.0], x),                // on the side: the side
            ([10.0, 5.0, 9.5], up),               // facing up there: the top (0.5 away)
            ([50.0, 5.0, 10.0], up),              // far from all
            ([5.0, 1.0, 10.0], [0.0, 0.0, -1.0]), // facing the other way
        ];
        let got = faces_on(&faces, &[top, pad, side], 2.5);
        assert_eq!(got, vec![vec![0, 3], vec![1], vec![2]]);
    }

    #[test]
    fn a_couple_spread_over_points_gives_the_couple_and_no_force() {
        let pts = [
            [0.0, 0.0, 0.0],
            [20.0, 0.0, 0.0],
            [20.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
            [10.0, 5.0, 0.0],
        ];
        let w = [1.0, 2.0, 1.0, 3.0, 4.0];
        let m = [100.0, -250.0, 40.0];
        let f = couple_forces(&pts, &w, m).unwrap();
        let wsum: f64 = w.iter().sum();
        let c: Vec<f64> = (0..3)
            .map(|k| pts.iter().zip(&w).map(|(p, w)| p[k] * w).sum::<f64>() / wsum)
            .collect();
        let mut force = [0.0; 3];
        let mut couple = [0.0; 3];
        for (p, x) in pts.iter().zip(&f) {
            let r = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
            for k in 0..3 {
                force[k] += x[k];
            }
            couple[0] += r[1] * x[2] - r[2] * x[1];
            couple[1] += r[2] * x[0] - r[0] * x[2];
            couple[2] += r[0] * x[1] - r[1] * x[0];
        }
        for k in 0..3 {
            assert!(force[k].abs() < 1e-9, "{force:?}");
            assert!((couple[k] - m[k]).abs() < 1e-9, "{couple:?}");
        }
        // points on a line cannot carry a couple about that line
        let line = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        assert!(couple_forces(&line, &[1.0; 3], [1.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn the_mesh_must_fill_the_solid_within_one_per_cent() {
        assert!(volume_check(1000.0, 1009.0).is_ok());
        assert!(volume_check(1000.0, 991.0).is_ok());
        let e = volume_check(1000.0, 1011.0).unwrap_err();
        assert_eq!(e.code, "mesh_volume");
        assert!(e.message.contains("+1.10 %"), "{}", e.message);
        assert!(volume_check(1000.0, 985.0).is_err());
        assert!(volume_check(0.0, 1.0).is_err());
    }
}

/// A cylinder of 100 mm across and 100 mm high with a hole of 20 mm through it, held at the
/// bottom and pushed down at the top.
fn cylinder_with_a_hole(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 50, "b": 100}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 100, "operation": "cut"}),
    );
    rig.material("Steel S235");
    rig.support([30.0, 0.0, 0.0], "fixed");
    rig.force([30.0, 0.0, 100.0], 1000.0, [0.0, 0.0, -1.0]);
    rig
}

#[test]
fn a_mesh_over_the_node_limit_is_made_coarser_with_a_warning_when_the_size_is_automatic() {
    if !mesher() {
        return;
    }
    let mut rig = cylinder_with_a_hole("fem-coarsen");
    // a low cap of this session, so the part reaches it without a long solve
    rig.s.ext::<NodeCap>().0 = Some(12_000);
    let r = rig.ok("analysis.check", json!({"method": "fem"}));
    let fe = &r["fem"];
    assert!(f(&fe["nodes"]) <= 12_000.0, "{fe}");
    assert!(f(&fe["nodes"]) > 3_000.0, "not near the cap: {fe}");
    assert_eq!(fe["node_limit"], json!(12000));
    let c = &fe["coarsened"];
    assert!(c.is_object(), "the rule's mesh was not too large? {fe}");
    assert!(f(&c["wanted_nodes"]) > 12_000.0, "{c}");
    assert!(f(&fe["maxh_mm"]) > f(&c["wanted_maxh_mm"]), "{fe}");
    let w = r["warnings"].to_string();
    assert!(w.contains("coarser than the size rule wanted"), "{w}");
    assert!(w.contains("Element size (mm)"), "{w}");
    assert_ne!(r["status"], "no_reliable_value");
    assert_eq!(r["reliable"], json!(true));
    // a size given by the person is not changed: it is refused, with the field named
    rig.ok("analysis.set_options", json!({"mesh_size": 2.0}));
    let (code, m) = rig.err("analysis.check", json!({"method": "fem"}));
    assert_eq!(code, "mesh_too_large");
    assert!(m.contains("you gave (2.00 mm)"), "{m}");
}

#[test]
fn auto_on_a_body_that_cannot_be_meshed_gives_no_reliable_value() {
    if !mesher() {
        return;
    }
    let mut rig = cylinder_with_a_hole("fem-auto-no-value");
    // a size too fine for the cap, given in the setup: auto cannot make the analysis
    rig.ok("analysis.set_options", json!({"mesh_size": 0.5}));
    rig.s.ext::<NodeCap>().0 = Some(12_000);
    let r = rig.ok("analysis.check", json!({"overlay": true}));
    assert_eq!(r["method"], "beam");
    assert_eq!(r["reliable"], json!(false));
    assert_eq!(r["status"], "no_reliable_value");
    assert!(r["min_safety"].is_null());
    assert!(r.get("overlay").is_none());
    assert!(
        r["message"]
            .as_str()
            .unwrap()
            .starts_with("No reliable value: the body is not slender"),
        "{r}"
    );
    let w = r["warnings"].to_string();
    assert!(
        w.contains("could not be made") && w.contains("Element size (mm)"),
        "{w}"
    );
    // the reports say it too and have no numbers for it
    rig.ok("analysis.report", json!({"path": "fem-no-value"}));
    let text = std::fs::read_to_string(rig.dir.join("fem-no-value.txt")).unwrap();
    assert!(
        text.contains("No reliable value: the body is not slender"),
        "{text}"
    );
    assert!(!text.contains("Smallest safety factor:"), "{text}");
    assert!(!text.contains("Largest deflection"), "{text}");
    assert!(rig.dir.join("fem-no-value.png").exists());
    let ctx = sf_analysis::report::Context {
        doc_name: "d".into(),
        doc_id: "d".into(),
        date: "2026-10-25".into(),
        supports: vec![],
        loads: vec![],
    };
    let scene = format!("{:?}", sf_analysis::report::sheet(&r, &ctx));
    assert!(
        scene.contains("No reliable value: the body is not"),
        "picture"
    );
    assert!(!scene.contains("Largest stress"), "picture");
}
