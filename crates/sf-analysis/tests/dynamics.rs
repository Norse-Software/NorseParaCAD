#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `analysis.frequency` and `analysis.stackup` as an agent gives them (wave 6): a frame model in
//! JSON and a real part (a box built by the geometry kernel, held by its stress-check supports)
//! against the textbook beam frequencies written here, the answer's fields, and a stack-up with
//! its hand sums and a seeded Monte Carlo run.

mod common;

use common::{Rig, f, near};
use serde_json::json;
use std::f64::consts::PI;

const E_STEEL: f64 = 210_000.0;

/// `(beta L)^2 / (2 pi L^2) sqrt(E I / (rho A))` with rho in g/cm^3.
fn beam_hz(beta_l: f64, l: f64, e: f64, i: f64, rho: f64, a: f64) -> f64 {
    beta_l * beta_l / (2.0 * PI * l * l) * (e * i / (rho * 1e-9 * a)).sqrt()
}

#[test]
fn a_frame_cantilever_in_json_has_the_textbook_frequency_and_shapes() {
    let mut rig = Rig::new("freq-frame");
    let r = rig.ok(
        "analysis.frequency",
        json!({
            "frame": {
                "nodes": [[0, 0, 0], [1000, 0, 0]],
                "members": [{"nodes": [0, 1], "section": {"shape": "rect", "b": 20, "h": 40},
                             "material": "Aluminium 6061-T6"}],
                "supports": [{"node": 0, "kind": "fixed"}],
            },
            "modes": 3,
            "elements_per_member": 12,
        }),
    );
    let m = rig.ok("analysis.material", json!({"name": "Aluminium 6061-T6"}));
    let (e, rho) = (f(&m["youngs_modulus_mpa"]), f(&m["density_g_per_cm3"]));
    // upright (h = 40 along z): I = 20 * 40^3 / 12; sideways: I = 40 * 20^3 / 12
    let up = beam_hz(1.875_104, 1000.0, e, 20.0 * 64_000.0 / 12.0, rho, 800.0);
    let side = beam_hz(1.875_104, 1000.0, e, 40.0 * 8000.0 / 12.0, rho, 800.0);
    let modes = r["modes"].as_array().unwrap();
    assert_eq!(modes.len(), 3);
    assert!(near(f(&modes[0]["frequency_hz"]), side, 1e-3), "{r}");
    assert!(near(f(&modes[1]["frequency_hz"]), up, 1e-3), "{r}");
    assert_eq!(modes[0]["kind"], "bending");
    assert_eq!(modes[0]["number"], 1);
    // a shape for every mesh node: 13 nodes on one member of 12 elements
    assert_eq!(r["mesh"]["nodes"].as_array().unwrap().len(), 13);
    assert_eq!(r["mesh"]["elements"].as_array().unwrap().len(), 12);
    assert_eq!(modes[0]["shape"].as_array().unwrap().len(), 13);
    assert_eq!(modes[0]["shape"][0].as_array().unwrap().len(), 6);
    assert!(near(f(&modes[0]["period_s"]), 1.0 / side, 1e-3));
    assert_eq!(r["source"], "frame");
    assert_eq!(r["disclaimer"], "Indicative result, not a certification");
    assert!(r["note"].as_str().unwrap().contains("Euler-Bernoulli"));
    // without shapes
    let r = rig.ok(
        "analysis.frequency",
        json!({
            "frame": {
                "nodes": [[0, 0, 0], [1000, 0, 0]],
                "members": [{"nodes": [0, 1], "section": {"shape": "circle", "d": 30}}],
                "supports": [{"node": 0}],
            },
            "shapes": false,
        }),
    );
    assert!(r["modes"][0]["shape"].is_null());
    assert_eq!(r["modes"].as_array().unwrap().len(), 6);
}

#[test]
fn a_box_part_held_at_one_end_is_a_cantilever_and_at_both_ends_pinned_a_simple_beam() {
    let mut rig = Rig::new("freq-part");
    let (l, a) = (200.0, 10.0);
    rig.bar(l, a, a);
    rig.material("Steel S235");
    let s1 = rig.support([0.0, 5.0, 5.0], "fixed");
    // no load is needed for the frequencies
    let r = rig.ok("analysis.frequency", json!({"modes": 2}));
    let rho = f(&rig.ok("analysis.material", json!({"name": "Steel S235"}))["density_g_per_cm3"]);
    let i = a.powi(4) / 12.0;
    let want = beam_hz(1.875_104, l, E_STEEL, i, rho, a * a);
    // a square bar: the two bending directions have the same frequency
    for k in 0..2 {
        let got = f(&r["modes"][k]["frequency_hz"]);
        assert!(near(got, want, 5e-3), "mode {k}: {got} Hz, want {want} Hz");
    }
    assert_eq!(r["source"], "part");
    assert_eq!(r["part"]["material"], "Steel S235");
    assert!(near(f(&r["part"]["length_mm"]), l, 1e-9));
    assert_eq!(r["part"]["supports"][0]["kind"], "fixed");
    assert_eq!(r["part"]["supports"][0]["node"], 0);
    // the mass of the bar
    assert!(near(f(&r["total_mass_kg"]), l * a * a * rho * 1e-6, 1e-6));
    // both ends pinned
    rig.ok("analysis.remove", json!({"id": s1}));
    rig.support([0.0, 5.0, 5.0], "pinned");
    rig.support([200.0, 5.0, 5.0], "pinned");
    let r = rig.ok("analysis.frequency", json!({"modes": 1}));
    let want = PI / (2.0 * l * l) * (E_STEEL * i / (rho * 1e-9 * a * a)).sqrt();
    let got = f(&r["modes"][0]["frequency_hz"]);
    assert!(near(got, want, 5e-3), "{got} Hz, want {want} Hz");
    assert_eq!(r["rigid_modes"], 0, "{r}");
}

#[test]
fn the_frequency_command_says_plainly_what_is_wrong() {
    let mut rig = Rig::new("freq-errors");
    let (code, msg) = rig.err(
        "analysis.frequency",
        json!({"frame": {"nodes": [[0, 0, 0], [100, 0, 0]],
                         "members": [{"nodes": [0, 2], "section": {"shape": "circle", "d": 5}}]}}),
    );
    assert_eq!(code, "bad_model");
    assert!(msg.contains("node"), "{msg}");
    let (_, msg) = rig.err(
        "analysis.frequency",
        json!({"frame": {"nodes": [[0, 0, 0], [100, 0, 0]],
                         "members": [{"nodes": [0, 1], "section": {"shape": "star"}}]}}),
    );
    assert!(msg.contains("star"), "{msg}");
    let (code, _) = rig.err(
        "analysis.frequency",
        json!({"frame": {"nodes": [[0, 0, 0], [100, 0, 0]],
                         "members": [{"nodes": [0, 1], "section": {"shape": "circle", "d": 5},
                                      "material": "Cheese"}]}}),
    );
    assert_eq!(code, "unknown_material");
    // a part with no support
    rig.bar(100.0, 10.0, 10.0);
    rig.material("Steel S235");
    let (code, _) = rig.err("analysis.frequency", json!({}));
    assert_eq!(code, "no_support");
}

#[test]
fn the_stackup_command_gives_the_hand_sums_and_a_repeatable_monte_carlo_run() {
    let mut rig = Rig::new("stackup");
    let args = json!({
        "dimensions": [
            {"name": "Housing", "nominal": 50, "tolerance": 0.1},
            {"name": "Shaft", "nominal": 49.8, "upper": 0, "lower": -0.05, "direction": "-"},
        ],
        "lower_limit": 0.05,
        "samples": 20000,
        "seed": 7,
    });
    let r = rig.ok("analysis.stackup", args.clone());
    // 50 - 49.8; largest 50.1 - 49.75, smallest 49.9 - 49.8
    assert!(near(f(&r["nominal"]), 0.2, 1e-9));
    assert!(near(f(&r["worst_case"]["max"]), 0.35, 1e-9));
    assert!(near(f(&r["worst_case"]["min"]), 0.1, 1e-9));
    assert_eq!(r["worst_case"]["within_limits"], true);
    // middles 50 and 49.775, half bands 0.1 and 0.025
    let rss = (0.01f64 + 0.000_625).sqrt();
    assert!(near(f(&r["rss"]["max"]), 0.225 + rss, 1e-6));
    assert!(near(f(&r["statistical"]["std_dev"]), rss / 3.0, 1e-6));
    assert_eq!(r["monte_carlo"]["samples"], 20000);
    assert_eq!(
        r["monte_carlo"]["histogram"]["counts"]
            .as_array()
            .unwrap()
            .len(),
        30
    );
    assert!(near(f(&r["shares"][0]["variance"]), 0.01 / 0.010_625, 1e-6));
    assert_eq!(r["dimensions"][1]["sensitivity"], -1.0);
    assert!(r["warnings"].as_array().unwrap().len() == 1);
    assert_eq!(r["disclaimer"], "Indicative result, not a certification");
    let again = rig.ok("analysis.stackup", args);
    assert_eq!(r["monte_carlo"], again["monte_carlo"]);
    // no Monte Carlo without samples
    let r = rig.ok(
        "analysis.stackup",
        json!({"dimensions": [{"nominal": 10, "tolerance": 0.1}]}),
    );
    assert!(r["monte_carlo"].is_null());
    assert_eq!(r["shares"][0]["name"], "D1");
    let (code, _) = rig.err(
        "analysis.stackup",
        json!({"dimensions": [{"nominal": 10, "tolerance": 0.1, "upper": 0.2}]}),
    );
    assert_eq!(code, "invalid_input");
}
