#![allow(clippy::unwrap_used, clippy::expect_used)]
//! All the bodies of a part checked together, second part (F17.6): a material per body, gaps
//! that close under the load and weak stabilising springs, against hand calculations written
//! here (the material constants are read from the table, the formulas are the test's own):
//!
//! * two bars 10 x 10 x 50 stacked (steel below, aluminium above), the bottom held, 10 MPa on the
//!   top, bonded: in series the top moves `sigma (L / E1 + L / E2)`; the stress is 10 MPa in both,
//!   so each body's smallest safety factor is its own yield strength over 10 (away from the held
//!   face); under gravity alone the support carries `g (rho1 + rho2) V`.
//! * two cantilevers 200 x 20 x 5 one above the other with a gap of 2 mm (steel above, aluminium
//!   below), both clamped, 100 N down on the end of the upper one, frictionless with gaps that
//!   close: they meet at the tip, `R = (F s1 - g) / (s1 + s2)` with the Timoshenko tip
//!   compliance `s = L^3 / (3 E I) + L / (kappa G A)`; with 10 N they do not meet.
//! * a body held only through a frictionless contact: with the weak stabilising springs it is
//!   held, the top moves `sigma L / E` and the springs carry next to nothing.
//!
//! The tests that mesh skip (and say `SKIPPED`) when the mesher library is not there;
//! `SF_NETGEN_REQUIRE=1` makes that a failure.

mod common;

use common::*;
use serde_json::{Value, json};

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

/// A box as a new body of the part.
fn new_body(rig: &mut Rig, size: [f64; 3], at: [f64; 3]) {
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": size[0], "b": size[1], "c": size[2], "origin": at,
               "operation": "new"}),
    );
}

/// (E, nu, yield, density g/cm3) of a material of the table.
fn constants(rig: &mut Rig, name: &str) -> (f64, f64, f64, f64) {
    let m = rig.ok("analysis.material", json!({"name": name}));
    (
        f(&m["youngs_modulus_mpa"]),
        f(&m["poisson_ratio"]),
        f(&m["yield_strength_mpa"]),
        f(&m["density_g_per_cm3"]),
    )
}

fn warnings(r: &Value) -> Vec<String> {
    r["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w.as_str().map(str::to_owned))
        .collect()
}

/// Two bars 10 x 10 x 50 stacked (z 0..50 and 50..100), the lower of S235 (the check's
/// material), the upper of aluminium 6061-T6 (its own), the bottom fixed, element size 2.5.
fn mixed(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.bar(10.0, 10.0, 50.0);
    new_body(&mut rig, [10.0, 10.0, 50.0], [0.0, 0.0, 50.0]);
    rig.material("Steel S235");
    rig.ok(
        "analysis.set_body_material",
        json!({"body": "Solid2", "material": "Aluminium 6061-T6"}),
    );
    rig.support([5.0, 5.0, 0.0], "fixed");
    rig.ok(
        "analysis.set_options",
        json!({"method": "fem", "mesh_size": 2.5}),
    );
    rig
}

#[test]
fn a_material_per_body_is_kept_in_the_setup_checked_and_undone() {
    let mut rig = Rig::new("bodies-materials");
    rig.bar(10.0, 10.0, 50.0);
    new_body(&mut rig, [10.0, 10.0, 50.0], [0.0, 0.0, 50.0]);
    rig.material("Steel S235");
    let v = rig.ok(
        "analysis.set_body_material",
        json!({"body": "Solid2", "material": "Aluminium 6061-T6"}),
    );
    assert_eq!(v["body_materials"]["Solid2"], "Aluminium 6061-T6");
    let bodies = v["body_materials_used"].as_array().unwrap();
    assert_eq!(bodies[0]["material_used"], "Steel S235");
    assert_eq!(bodies[1]["material_used"], "Aluminium 6061-T6");
    assert_eq!(bodies[1]["own_material"], "Aluminium 6061-T6");
    assert!(bodies[0]["own_material"].is_null());
    let m = rig.ok("analysis.material", json!({"body": "Solid2"}));
    assert_eq!(m["name"], "Aluminium 6061-T6");
    let m = rig.ok("analysis.material", json!({"body": "Solid1"}));
    assert_eq!(m["name"], "Steel S235");
    // refused: a body the part does not have, a material not in the table
    let (code, _) = rig.err(
        "analysis.set_body_material",
        json!({"body": "Solid9", "material": "Brass"}),
    );
    assert_eq!(code, "unknown_body");
    let (code, _) = rig.err(
        "analysis.set_body_material",
        json!({"body": "Solid1", "material": "Cheese"}),
    );
    assert_eq!(code, "unknown_material");
    // undo takes it back; an empty material goes back to the check's
    rig.ok("session.undo", json!({}));
    let v = rig.ok("analysis.setup", json!({}));
    assert!(
        v["body_materials"].as_object().is_none_or(|o| o.is_empty()),
        "{v}"
    );
    rig.ok(
        "analysis.set_body_material",
        json!({"body": "Solid2", "material": "Brass"}),
    );
    let v = rig.ok(
        "analysis.set_body_material",
        json!({"body": "Solid2", "material": ""}),
    );
    assert_eq!(v["body_materials_used"][1]["material_used"], "Steel S235");
    // the options of the contact: kept, checked, 0 and false go back
    let v = rig.ok(
        "analysis.set_options",
        json!({"contact": "frictionless", "contact_gap": 0.5, "contact_stabilise": true}),
    );
    assert_eq!(v["options"]["contact_gap"], json!(0.5));
    assert_eq!(v["options"]["contact_stabilise"], json!(true));
    let v = rig.ok(
        "analysis.set_options",
        json!({"contact_gap": 0, "contact_stabilise": false}),
    );
    assert!(v["options"].get("contact_gap").is_none(), "{v}");
    assert!(v["options"].get("contact_stabilise").is_none(), "{v}");
    for bad in [json!(-1.0), json!(51.0)] {
        let (code, _) = rig.err("analysis.set_options", json!({"contact_gap": bad}));
        assert_eq!(code, "invalid_input");
    }
    // a part with no material of its own: a body given one is checked with it, the other asks
    let mut bare = Rig::new("bodies-materials-bare");
    bare.bar(10.0, 10.0, 50.0);
    new_body(&mut bare, [10.0, 10.0, 50.0], [0.0, 0.0, 50.0]);
    bare.support([5.0, 5.0, 0.0], "fixed");
    bare.force([10.0, 5.0, 25.0], 100.0, [-1.0, 0.0, 0.0]);
    bare.ok(
        "analysis.set_body_material",
        json!({"body": "Solid1", "material": "Steel S235"}),
    );
    let r = bare.ok(
        "analysis.check",
        json!({"body": "Solid1", "method": "beam"}),
    );
    assert_eq!(r["material"]["name"], "Steel S235");
    let v = bare.run("analysis.check", json!({"all_bodies": true}));
    assert_eq!(v["error"]["code"], "no_material", "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("analysis.set_body_material"),
        "{v}"
    );
}

#[test]
fn two_bars_of_different_materials_shorten_in_series_and_weigh_their_own() {
    if !mesher() {
        return;
    }
    let mut rig = mixed("bodies-mixed");
    let (e1, _, y1, rho1) = constants(&mut rig, "Steel S235");
    let (e2, _, y2, rho2) = constants(&mut rig, "Aluminium 6061-T6");
    rig.ok(
        "analysis.add_load",
        json!({"kind": "pressure", "face": {"near": [5.0, 5.0, 100.0]}, "pressure": 10.0}),
    );
    let r = rig.ok(
        "analysis.check",
        json!({"all_bodies": true, "overlay": true}),
    );
    let hand = 10.0 * 50.0 / e1 + 10.0 * 50.0 / e2;
    let top = f(&r["max_deflection"]["mm"]);
    println!("top {top:.6e} against {hand:.6e}");
    // the held bottom stops the swelling there: 0.3 % stiffer for one bar (fem_bodies.rs)
    assert!(near(top, hand, 0.01), "top {top} against {hand}");
    // all of steel it would move 2 sigma L / E1: the aluminium counts
    assert!(top > 1.5 * (2.0 * 10.0 * 50.0 / e1));
    assert_eq!(r["max_deflection"]["body"], "Solid2");
    let bodies = r["fem"]["bodies"].as_array().unwrap();
    assert_eq!(bodies[0]["material"], "Steel S235");
    assert_eq!(bodies[1]["material"], "Aluminium 6061-T6");
    // the upper bar has no held face: 10 MPa away from the joint (at the joint the two bars
    // would swell sideways differently, nu sigma / E, and the bonded joint stops that: a few
    // per cent more there), so its smallest safety factor is a little under its yield over 10
    let s2 = f(&bodies[1]["min_safety"]);
    assert!(s2 <= y2 / 10.0 && s2 > 0.9 * y2 / 10.0, "{}", bodies[1]);
    assert!(near(f(&bodies[1]["max_von_mises_mpa"]), 10.0, 0.1));
    // the lower one's is at most its yield over 10 (the held face raises the stress)
    assert!(f(&bodies[0]["min_safety"]) <= y1 / 10.0 * 1.001);
    // the answer names both materials; the smallest safety factor is the weakest body's
    let mats = r["materials"].as_array().unwrap();
    assert_eq!(mats.len(), 2);
    let weakest = r["weakest"]["body"].as_str().unwrap();
    let k = usize::from(weakest == "Solid2");
    assert!(near(f(&r["min_safety"]), f(&bodies[k]["min_safety"]), 1e-9));
    assert_eq!(r["material"]["name"], bodies[k]["material"]);
    assert!(
        r["report"].as_array().unwrap().iter().any(|l| l
            .as_str()
            .unwrap()
            .starts_with("Materials: Solid1 Steel S235")),
        "{}",
        r["report"]
    );
    // the colour map uses each body's own strength: at mid-height of the upper bar
    // yield2 / 10, of the lower bar yield1 / 10
    let o = &r["overlay"];
    let at = |z: f64| -> f64 {
        let v: Vec<f64> = o["positions"]
            .as_array()
            .unwrap()
            .iter()
            .zip(o["safety"].as_array().unwrap())
            .filter(|(p, _)| (f(&p[2]) - z).abs() < 2.0)
            .filter_map(|(_, n)| n.as_f64())
            .collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    assert!(
        near(at(25.0), y1 / 10.0, 0.02),
        "{} against {}",
        at(25.0),
        y1 / 10.0
    );
    assert!(
        near(at(75.0), y2 / 10.0, 0.02),
        "{} against {}",
        at(75.0),
        y2 / 10.0
    );
    // the report lists each body with its material and its results
    let rep = rig.ok(
        "analysis.report",
        json!({"all_bodies": true, "path": "mixed", "overwrite": true}),
    );
    let text = std::fs::read_to_string(rep["text_path"].as_str().unwrap()).unwrap();
    assert!(
        text.contains("Solid2: Aluminium 6061-T6 (E 68900 MPa"),
        "{text}"
    );
    assert!(
        text.contains("Solid1 (Steel S235): largest von Mises"),
        "{text}"
    );
    // under gravity alone the support carries the weight of both, each of its own density
    rig.ok("analysis.remove", json!({"id": "L1"}));
    rig.ok("analysis.add_load", json!({"kind": "gravity"}));
    let r = rig.ok("analysis.check", json!({"all_bodies": true}));
    let weight = 9.81 * (rho1 + rho2) * 1e-6 * 5000.0;
    let held = f(&r["fem"]["reaction_total_n"][2]);
    assert!(near(held, weight, 1e-6), "{held} against {weight}");
}

/// Two cantilevers 200 x 20 x 5, the lower (aluminium) at z 0..5, the upper (steel) at z 7..12
/// (a gap of 2), both clamped at x = 0, `force` down on the end face of the upper one.
fn cantilevers(label: &str, force: f64) -> Rig {
    let mut rig = Rig::new(label);
    rig.bar(200.0, 20.0, 5.0);
    new_body(&mut rig, [200.0, 20.0, 5.0], [0.0, 0.0, 7.0]);
    rig.material("Steel S235");
    rig.ok(
        "analysis.set_body_material",
        json!({"body": "Solid1", "material": "Aluminium 6061-T6"}),
    );
    rig.support([0.0, 10.0, 2.5], "fixed");
    rig.support([0.0, 10.0, 9.5], "fixed");
    rig.force([200.0, 10.0, 9.5], force, [0.0, 0.0, -1.0]);
    rig.ok(
        "analysis.set_options",
        json!({"method": "fem", "mesh_size": 5, "contact": "frictionless"}),
    );
    rig
}

#[test]
fn two_cantilevers_with_a_gap_meet_at_the_tip_once_the_gap_may_close() {
    if !mesher() {
        return;
    }
    let (l, b, h, gap) = (200.0f64, 20.0f64, 5.0f64, 2.0f64);
    let mut rig = cantilevers("bodies-gap", 100.0);
    let (e_steel, nu_steel, ..) = constants(&mut rig, "Steel S235");
    let (e_al, nu_al, ..) = constants(&mut rig, "Aluminium 6061-T6");
    let s = |e: f64, nu: f64| {
        let g = e / (2.0 * (1.0 + nu));
        l.powi(3) / (3.0 * e * b * h.powi(3) / 12.0) + l / (5.0 / 6.0 * g * b * h)
    };
    let (s1, s2) = (s(e_steel, nu_steel), s(e_al, nu_al));
    // without closing gaps a gap of 2 (more than a quarter of the element size) is no contact
    let r = rig.ok("analysis.check", json!({"all_bodies": true}));
    assert_eq!(r["contact"]["pairs"], json!([]), "{}", r["contact"]);
    assert!(near(f(&r["max_deflection"]["mm"]), 100.0 * s1, 0.02));
    // with gaps up to 3 mm that may close: they meet at the tip
    rig.ok("analysis.set_options", json!({"contact_gap": 3.0}));
    let r = rig.ok("analysis.check", json!({"all_bodies": true}));
    let c = &r["contact"];
    assert_eq!(c["close_gaps"], json!(true));
    assert_eq!(c["settled"], json!(true), "{c}");
    let p = &c["pairs"][0];
    let want = (100.0 * s1 - gap) / (s1 + s2);
    // the force on the lower body (Solid1), whichever is first in the pair
    let fz = f(&p["force_n"][2]);
    let on_lower = if p["bodies"][0] == "Solid1" { fz } else { -fz };
    println!(
        "R {:.3} N against {want:.3} N; {} passes; pair {p}",
        -on_lower, c["passes"]
    );
    assert!(
        near(-on_lower, want, 0.04),
        "R {} against {want}",
        -on_lower
    );
    assert!(near(f(&p["start_gap_mm"][0]), gap, 0.01), "{p}");
    assert!(near(f(&p["start_gap_mm"][1]), gap, 0.01), "{p}");
    assert_eq!(p["gap_closed"], json!(true));
    assert!(p["closed_points"].as_u64().unwrap() > 0);
    // only a small part presses: the tip
    assert!(p["pressing_points"].as_u64().unwrap() * 10 < p["points"].as_u64().unwrap());
    // the upper tip came down by the gap and the lower tip's deflection
    assert!(near(f(&r["max_deflection"]["mm"]), gap + want * s2, 0.03));
    assert!(
        r["report"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().contains("closed at")),
        "{}",
        r["report"]
    );
    // a smaller load: the gap stays open, nothing passes
    let mut rig = cantilevers("bodies-gap-open", 10.0);
    rig.ok("analysis.set_options", json!({"contact_gap": 3.0}));
    let r = rig.ok("analysis.check", json!({"all_bodies": true}));
    let p = &r["contact"]["pairs"][0];
    assert_eq!(p["gap_closed"], json!(false), "{p}");
    assert_eq!(p["pressing_points"], json!(0));
    assert!(f(&p["force_n"][2]).abs() < 1e-9);
    // a bonded contact does not close gaps: a warning says so
    rig.ok("analysis.set_options", json!({"contact": "bonded"}));
    let r = rig.ok("analysis.check", json!({"all_bodies": true}));
    assert!(
        warnings(&r)
            .iter()
            .any(|w| w.contains("frictionless contact only")),
        "{:?}",
        warnings(&r)
    );
}

#[test]
fn weak_stabilising_springs_hold_a_body_held_only_through_a_frictionless_contact() {
    if !mesher() {
        return;
    }
    let mut rig = Rig::new("bodies-stabilise");
    rig.bar(10.0, 10.0, 50.0);
    new_body(&mut rig, [10.0, 10.0, 50.0], [0.0, 0.0, 50.0]);
    rig.material("Steel S235");
    let (e, ..) = constants(&mut rig, "Steel S235");
    rig.support([5.0, 5.0, 0.0], "fixed");
    rig.ok(
        "analysis.add_load",
        json!({"kind": "pressure", "face": {"near": [5.0, 5.0, 100.0]}, "pressure": 10.0}),
    );
    rig.ok(
        "analysis.set_options",
        json!({"method": "fem", "mesh_size": 2.5, "contact": "frictionless"}),
    );
    let (code, _) = rig.err("analysis.check", json!({"all_bodies": true}));
    assert_eq!(code, "not_held");
    let v = rig.run("analysis.check", json!({"all_bodies": true}));
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("contact_stabilise"),
        "{v}"
    );
    rig.ok("analysis.set_options", json!({"contact_stabilise": true}));
    let r = rig.ok("analysis.check", json!({"all_bodies": true}));
    let hand = 10.0 * 100.0 / e;
    let top = f(&r["max_deflection"]["mm"]);
    assert!(near(top, hand, 0.01), "{top} against {hand}");
    let c = &r["contact"];
    assert!(f(&c["stabilise_n_per_mm3"]) > 0.0);
    let p = &c["pairs"][0];
    let held: f64 = (0..3)
        .map(|k| f(&p["stabilising_force_n"][k]).powi(2))
        .sum::<f64>()
        .sqrt();
    println!("the stabilising springs carry {held} N of the 1000 N");
    assert!(held < 1e-3 * 1000.0, "{p}");
    assert!(near(f(&p["force_n"][2]).abs(), 1000.0, 0.01), "{p}");
    assert!(
        !warnings(&r).iter().any(|w| w.contains("stabilising")),
        "{:?}",
        warnings(&r)
    );
}
