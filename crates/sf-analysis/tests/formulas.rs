#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The stress check of real parts (boxes built by the geometry kernel) against textbook
//! formulas written here, independently of the code: a cantilever, a simply supported beam, a
//! bar in tension, an Euler column, a stepped beam, a beam under its own weight and under a
//! pressure, a thin wall, and the safety factor and status.

mod common;

use common::{Rig, f, near};
use serde_json::json;
use std::f64::consts::PI;

const E_STEEL: f64 = 210_000.0;
const SY_S235: f64 = 235.0;

#[test]
fn cantilever_with_a_tip_load_down_has_6fl_over_bh2_and_4fl3_over_ebh3() {
    let mut rig = Rig::new("cantilever");
    // 100 long (x), b = 10 wide (y), h = 5 high (z, the way it bends)
    let (l, b, h, force) = (100.0, 10.0, 5.0, 100.0);
    rig.bar(l, b, h);
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 2.5], "fixed");
    rig.force([100.0, 5.0, 2.5], force, [0.0, 0.0, -1.0]);
    let r = rig.check();
    let sigma = 6.0 * force * l / (b * h * h);
    let delta = 4.0 * force * l.powi(3) / (E_STEEL * b * h.powi(3));
    // (the deflection is integrated exactly for a constant section with point loads, so it is
    // held to 0.1 per cent, though 1 per cent is what is asked)
    let got_s = f(&r["beam"]["max_sigma_mpa"]);
    let got_d = f(&r["beam"]["max_deflection_mm"]);
    assert!(near(got_s, sigma, 0.01), "sigma {got_s} want {sigma}");
    assert!(near(got_d, delta, 0.001), "delta {got_d} want {delta}");
    assert_eq!(r["beam"]["case"], "cantilever");
    // n = Sy / sigma, under 1: it fails
    let n = f(&r["min_safety"]);
    assert!(near(n, SY_S235 / sigma, 0.01), "{n}");
    assert_eq!(r["status"], "fails");
    assert_eq!(r["disclaimer"], "Indicative result, not a certification");
    assert!(
        r["report"][0]
            .as_str()
            .unwrap()
            .contains("not a certification")
    );
    // the weakest place is at the clamped end, on the top or the bottom face
    let at = &r["weakest"]["location"];
    assert!(f(&at[0]) < 2.0, "{at}");
    assert!(
        f(&at[2]).abs() < 1e-6 || (f(&at[2]) - h).abs() < 1e-6,
        "{at}"
    );
    // the deflection grows towards the tip: largest at the far end
    assert!(f(&r["beam"]["max_deflection_at"][0]) > 99.0);
    assert!(r["beam"]["slender"].as_bool().unwrap());
    // nothing pushes along the beam: no buckling
    assert!(r["beam"]["buckling"].is_null());
}

#[test]
fn the_same_cantilever_loaded_sideways_bends_about_the_other_axis() {
    let mut rig = Rig::new("sideways");
    let (l, force) = (100.0, 100.0);
    rig.bar(l, 10.0, 5.0);
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 2.5], "fixed");
    rig.force([100.0, 5.0, 2.5], force, [0.0, -1.0, 0.0]);
    let r = rig.check();
    // now b = 5 (z) and h = 10 (y)
    let (b, h) = (5.0, 10.0);
    let sigma = 6.0 * force * l / (b * h * h);
    let delta = 4.0 * force * l.powi(3) / (E_STEEL * b * h.powi(3));
    assert!(near(f(&r["beam"]["max_sigma_mpa"]), sigma, 0.01), "{r}");
    assert!(near(f(&r["beam"]["max_deflection_mm"]), delta, 0.001));
    assert_eq!(r["status"], "marginal");
}

#[test]
fn simply_supported_beam_with_a_central_load_has_fl_over_4_and_fl3_over_48ei() {
    let mut rig = Rig::new("simple");
    let (l, b, h, force) = (200.0, 10.0, 6.0, 500.0);
    rig.bar(l, b, h);
    rig.material("Steel S355");
    rig.support([0.0, 5.0, 3.0], "pinned");
    rig.support([200.0, 5.0, 3.0], "pinned");
    // on the top face: its centroid is in the middle of the span
    rig.force([100.0, 5.0, 6.0], force, [0.0, 0.0, -1.0]);
    let r = rig.check();
    assert_eq!(r["beam"]["case"], "simply_supported");
    let i = b * h.powi(3) / 12.0;
    let m = force * l / 4.0;
    let sigma = m * (h / 2.0) / i;
    let delta = force * l.powi(3) / (48.0 * E_STEEL * i);
    assert!(near(f(&r["beam"]["max_sigma_mpa"]), sigma, 0.01), "{r}");
    assert!(near(f(&r["beam"]["max_deflection_mm"]), delta, 0.001));
    assert!((f(&r["beam"]["max_deflection_at"][0]) - 100.0).abs() < 2.0);
    assert!(near(f(&r["min_safety"]), 355.0 / sigma, 0.01));
    assert!(near(f(&r["beam"]["span_mm"]), l, 1e-6));
}

#[test]
fn a_bar_in_tension_has_f_over_a_and_no_buckling() {
    let mut rig = Rig::new("tension");
    let force = 1000.0;
    rig.bar(100.0, 10.0, 10.0);
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 5.0], "fixed");
    rig.force([100.0, 5.0, 5.0], force, [1.0, 0.0, 0.0]);
    let r = rig.check();
    let sigma = force / (10.0 * 10.0);
    for st in r["beam"]["stations"].as_array().unwrap() {
        assert!(near(f(&st["sigma_mpa"]), sigma, 1e-6), "{st}");
        assert!(near(f(&st["axial_n"]), force, 1e-6));
    }
    assert!(f(&r["beam"]["max_deflection_mm"]) < 1e-9);
    assert!(r["beam"]["buckling"].is_null());
    assert!(near(f(&r["min_safety"]), SY_S235 / sigma, 1e-6));
    assert_eq!(r["status"], "ok");
}

#[test]
fn an_euler_column_buckles_at_pi2_ei_over_kl2() {
    let mut rig = Rig::new("euler");
    let (l, a, force) = (200.0, 10.0, 1000.0);
    rig.bar(l, a, a);
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 5.0], "fixed");
    rig.force([200.0, 5.0, 5.0], force, [-1.0, 0.0, 0.0]);
    let i = a.powi(4) / 12.0;
    let r = rig.check();
    let bk = &r["beam"]["buckling"];
    // a cantilever column: K = 2
    let pcr = PI * PI * E_STEEL * i / (2.0 * l).powi(2);
    assert_eq!(f(&bk["k"]), 2.0);
    assert!(near(f(&bk["p_cr_n"]), pcr, 0.01), "{bk} want {pcr}");
    assert!(near(f(&bk["safety"]), pcr / force, 0.01));
    assert!(near(f(&bk["compression_n"]), force, 1e-6));
    // compression stress F / A
    assert!(near(f(&r["beam"]["max_sigma_mpa"]), force / (a * a), 1e-6));
    assert!(
        r["regions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["kind"] == "buckling")
    );
    // pinned ends: K = 1, four times the load
    rig.ok("analysis.set_options", json!({"buckling_k": 1.0}));
    let r = rig.check();
    let pcr1 = PI * PI * E_STEEL * i / l.powi(2);
    assert!(near(f(&r["beam"]["buckling"]["p_cr_n"]), pcr1, 0.01));
    // a heavier load: buckling governs the status
    rig.ok("analysis.clear", json!({}));
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 5.0], "fixed");
    rig.force([200.0, 5.0, 5.0], 12_000.0, [-1.0, 0.0, 0.0]);
    let r = rig.check();
    assert_eq!(r["weakest"]["kind"], "buckling");
    assert!(near(f(&r["min_safety"]), pcr / 12_000.0, 0.01));
    assert_eq!(r["status"], "fails");
}

#[test]
fn a_stepped_beam_is_weakest_in_its_thin_part_and_the_shoulder_is_a_notch() {
    let mut rig = Rig::new("stepped");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 50, "b": 10, "c": 10}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 50, "b": 10, "c": 5, "origin": [50, 0, 0]}),
    );
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 5.0], "fixed");
    let force = 100.0;
    rig.force([100.0, 5.0, 2.5], force, [0.0, 0.0, -1.0]);
    let r = rig.check();
    // thin section 10 x 5 at 50 mm from the load: sigma = 6 F 50 / (10 * 25)
    let thin = 6.0 * force * 50.0 / (10.0 * 25.0);
    // thick section 10 x 10 at 100 mm from the load: sigma = 6 F 100 / (10 * 100)
    let thick = 6.0 * force * 100.0 / (10.0 * 100.0);
    assert!(thin > thick);
    let got = f(&r["beam"]["max_sigma_mpa"]);
    assert!(near(got, thin, 0.03), "{got} want {thin}");
    let at = f(&r["regions"][0]["location"][0]);
    assert!((50.0..56.0).contains(&at), "the thin part governs, at {at}");
    // the thick root has the thick stress
    let first = &r["beam"]["stations"][0];
    assert!(near(f(&first["sigma_mpa"]), thick, 0.01), "{first}");
    // the shoulder: one sharp inside corner along y at x = 50, z = 5, Kt capped at 3
    let notches: Vec<&serde_json::Value> = r["regions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["kind"] == "notch")
        .collect();
    assert_eq!(notches.len(), 1, "{r}");
    let n = notches[0];
    assert!(
        (f(&n["location"][0]) - 50.0).abs() < 1e-6 && (f(&n["location"][2]) - 5.0).abs() < 1e-6
    );
    assert_eq!(f(&n["kt"]), 3.0);
    // steel yields locally: the notch is shown but not counted
    assert_eq!(n["counts"], json!(false));
    assert_eq!(r["weakest"]["kind"], "beam");
    assert!(near(
        f(&n["safety"]),
        SY_S235 / (3.0 * f(&n["nominal_mpa"])),
        1e-9
    ));
    // printed PLA: the notch counts and governs
    rig.material("PLA (printed)");
    let r = rig.check();
    assert_eq!(r["weakest"]["kind"], "notch");
    let n = r["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["kind"] == "notch")
        .unwrap()
        .clone();
    assert!(near(f(&r["min_safety"]), f(&n["safety"]), 1e-9));
    assert!(near(
        f(&n["safety"]),
        // printed PLA across the layers: 25 MPa (30 before the table was checked in F17.3)
        25.0 / (3.0 * f(&n["nominal_mpa"])),
        1e-9
    ));
}

#[test]
fn a_cantilever_under_its_own_weight_has_wl2_over_2_and_wl4_over_8ei() {
    let mut rig = Rig::new("weight");
    let (l, b, h) = (500.0, 20.0, 10.0);
    rig.bar(l, b, h);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 5.0], "fixed");
    rig.ok("analysis.add_load", json!({"kind": "gravity"}));
    let r = rig.check();
    // w = rho g A, rho = 7.85 g/cm3 = 7.85e-6 kg/mm3
    let w = 7.85e-6 * 9.81 * b * h;
    let i = b * h.powi(3) / 12.0;
    let sigma = w * l * l / 2.0 * (h / 2.0) / i;
    let delta = w * l.powi(4) / (8.0 * E_STEEL * i);
    assert!(near(f(&r["beam"]["max_sigma_mpa"]), sigma, 0.01), "{r}");
    assert!(near(f(&r["beam"]["max_deflection_mm"]), delta, 0.01));
    // a second gravity is refused
    let (code, _) = rig.err("analysis.add_load", json!({"kind": "gravity"}));
    assert_eq!(code, "gravity_exists");
}

#[test]
fn a_pressure_on_the_top_face_is_its_resultant_at_the_middle() {
    let mut rig = Rig::new("pressure");
    let (l, b, h, p) = (100.0, 10.0, 5.0, 0.1);
    rig.bar(l, b, h);
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 2.5], "fixed");
    rig.ok(
        "analysis.add_load",
        json!({"kind": "pressure", "face": {"near": [50, 5, 5]}, "pressure": p}),
    );
    let r = rig.check();
    // F = p * l * b, down, acting at l / 2: root moment F l / 2
    let force = p * l * b;
    let sigma = 6.0 * force * (l / 2.0) / (b * h * h);
    assert!(near(f(&r["beam"]["max_sigma_mpa"]), sigma, 0.01), "{r}");
}

#[test]
fn a_thin_wall_is_flagged() {
    let mut rig = Rig::new("thin");
    rig.bar(60.0, 20.0, 0.8);
    rig.material("PETG (printed)");
    rig.support([0.0, 10.0, 0.4], "fixed");
    rig.force([60.0, 10.0, 0.4], 1.0, [0.0, 0.0, -1.0]);
    let r = rig.check();
    let thin = r["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["kind"] == "thin_wall")
        .unwrap_or_else(|| panic!("no thin wall: {r}"))
        .clone();
    assert!(near(f(&thin["thinnest_mm"]), 0.8, 1e-6), "{thin}");
    assert_eq!(f(&thin["limit_mm"]), 1.2);
    // a wall of 2 mm is not thin
    let mut rig = Rig::new("thick");
    rig.bar(60.0, 20.0, 2.0);
    rig.material("PETG (printed)");
    rig.support([0.0, 10.0, 1.0], "fixed");
    rig.force([60.0, 10.0, 1.0], 1.0, [0.0, 0.0, -1.0]);
    let r = rig.check();
    assert!(
        !r["regions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["kind"] == "thin_wall")
    );
    // a limit above 2 mm finds it
    rig.ok("analysis.set_options", json!({"min_wall": 2.5}));
    let r = rig.check();
    assert!(
        r["regions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["kind"] == "thin_wall")
    );
}

#[test]
fn a_short_block_is_said_to_be_not_slender() {
    let mut rig = Rig::new("block");
    rig.bar(30.0, 20.0, 20.0);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 10.0], "fixed");
    rig.force([30.0, 10.0, 10.0], 100.0, [0.0, 0.0, -1.0]);
    let r = rig.check();
    assert_eq!(r["beam"]["slender"], json!(false));
    assert!(r["warnings"][0].as_str().unwrap().contains("not slender"));
}

#[test]
fn the_overlay_gives_every_corner_a_safety_factor_that_follows_the_beam() {
    let mut rig = Rig::new("overlay");
    rig.bar(100.0, 10.0, 5.0);
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 2.5], "fixed");
    rig.force([100.0, 5.0, 2.5], 50.0, [0.0, 0.0, -1.0]);
    let r = rig.ok("analysis.check", json!({"overlay": true}));
    let o = &r["overlay"];
    let pos = o["positions"].as_array().unwrap();
    let sf = o["safety"].as_array().unwrap();
    assert_eq!(pos.len(), sf.len());
    assert!(!o["triangles"].as_array().unwrap().is_empty());
    // a corner at the clamped top edge has the smallest factor: Sy / (6 F L / (b h^2))
    let want = SY_S235 / (6.0 * 50.0 * 100.0 / (10.0 * 25.0));
    let mut lowest = f64::INFINITY;
    for (p, s) in pos.iter().zip(sf) {
        let (x, z) = (f(&p[0]), f(&p[2]));
        if let Some(v) = s.as_f64() {
            lowest = lowest.min(v);
            if x < 1e-6 && (z - 5.0).abs() < 1e-6 {
                assert!(near(v, want, 0.01), "{v} want {want}");
            }
            // the tip carries no moment: as safe as it gets
            if x > 100.0 - 1e-6 {
                assert!(v > 50.0 * want, "{v}");
            }
        }
    }
    assert!(near(lowest, want, 0.01));
    // the overlay is only given when asked for
    assert!(rig.check().get("overlay").is_none());
}
