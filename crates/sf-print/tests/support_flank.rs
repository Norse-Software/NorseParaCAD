#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `print.support_suggest` for a cylinder lying on its side (radius r = 10, length L = 30, axis
//! along the plate's Y, middle at (100, 100)). Its flank rolls off the plate along the contact
//! line, so the overhang (faces within 45 degrees of straight down: |x| <= r sin 45 = 7.07 from
//! the line, about L r pi/2 = 471 mm2, 460.67 mm2 as meshed) is a strip along the line. The
//! surface is `h(x) = r - sqrt(r2 - x2)` over the plate at the sideways distance x, so it is
//! 1.5 mm over the plate from x = sqrt(r2 - (r - 1.5)2) = 5.27 on. The suggestion must put
//! shark fins under the strip, along the contact line and at x between 5.27 and 7.07, not only
//! mouse ears at the corners; what they hold is the strip within `reach` of the fins' contacts:
//! on the cylinder's surface the area between sideways distances x1 and x2 is
//! L r (asin(x2 / r) - asin(x1 / r)).

mod common;

use common::{Rig, f, near};
use serde_json::{Value, json};

const R: f64 = 10.0;
const L: f64 = 30.0;

fn lying() -> Rig {
    let mut rig = Rig::new("flank");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": R, "b": L}),
    );
    rig.ok("print.orient", json!({"set": [90, 0, 0]}));
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig
}

/// Surface of the cylinder between sideways distances x1 and x2 from the contact line, all
/// along the length `len`.
fn band(x1: f64, x2: f64, len: f64) -> f64 {
    len * R * ((x2 / R).asin() - (x1 / R).asin())
}

fn fins(v: &Value) -> Vec<Value> {
    v["result"]["supports"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["type"] == json!("shark_fin"))
        .cloned()
        .collect()
}

#[test]
fn a_lying_cylinder_gets_fins_along_its_contact_line_not_just_ears_at_the_corners() {
    let mut rig = lying();
    let c = rig.ok("print.check", json!({}));
    assert!(near(
        f(&c["bodies"][0]["overhang"]["area_mm2"]),
        460.673,
        1e-3
    ));
    let s = rig.full("print.support_suggest", json!({}));
    let fins = fins(&s);
    assert_eq!(fins.len(), 2, "one fin under each side of the flank: {s}");
    let edge = R * 45f64.to_radians().sin();
    let from = (R * R - (R - 1.5) * (R - 1.5)).sqrt();
    let mut sides = Vec::new();
    for fin in &fins {
        assert_eq!(fin["made"], json!(true), "{fin}");
        let x = f(&fin["at"][0]) - 100.0;
        // under the flank where it is 1.5 mm over the plate or more, inside the strip
        assert!(x.abs() > from && x.abs() < edge, "x = {x}");
        sides.push(x.signum());
        // along the contact line: the body's axis is the plate's Y
        let along = &fin["along"];
        assert!(
            near(f(&along[0]).abs() + f(&along[1]).abs(), 0.0, 1e-9),
            "{along}"
        );
        assert!(near(f(&along[2]).abs(), 1.0, 1e-9));
        // nearly the whole length of the body (L less the feet's margins)
        assert!(f(&fin["sizes"]["length"]) > 0.8 * L, "{fin}");
    }
    sides.sort_by(f64::total_cmp);
    assert_eq!(sides, vec![-1.0, 1.0], "one on each side");
    // ears only for corners; here the fins' feet reach them, so they are left out with a note
    assert!(
        s["result"]["supports"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["type"] == json!("shark_fin")),
        "{s}"
    );
    assert!(
        s["result"]["notes"]
            .to_string()
            .contains("too low for a support"),
        "the part nearest the plate is said to be left: {}",
        s["result"]["notes"]
    );
}

#[test]
fn the_check_reports_what_the_fins_hold_by_formula_and_a_longer_reach_holds_it_all() {
    let mut rig = lying();
    let s = rig.full("print.support_suggest", json!({"mouse_ears": false}));
    let fins = fins(&s);
    assert_eq!(fins.len(), 2);
    let total = 460.673;
    // the fins' zones: the contacts' hull grown by reach 4, so from |x| = x0 - 4 to the strip's
    // edge, over the whole length (the contacts span 24 mm, less 4 + 4 each end is more than L)
    let edge = R * 45f64.to_radians().sin();
    let c = rig.ok("print.check", json!({}));
    let b = &c["bodies"][0]["overhang"];
    assert_eq!(b["supports"], json!(2));
    let mut expect = 0.0;
    for fin in &fins {
        let x0 = (f(&fin["at"][0]) - 100.0).abs();
        let ys: Vec<f64> = fin["contacts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| f(&p[1]))
            .collect();
        let lo = (ys.iter().cloned().fold(f64::INFINITY, f64::min) - 4.0).max(100.0 - L / 2.0);
        let hi = (ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max) + 4.0).min(100.0 + L / 2.0);
        assert!(near(hi - lo, L, 1e-6), "the zone spans the body: {lo} {hi}");
        expect += band((x0 - 4.0).max(0.0), edge, hi - lo);
    }
    let held = f(&b["supported_mm2"]);
    // the mesh is a polygon and its resting facet is no overhang: a few percent under the
    // smooth cylinder
    assert!(
        (held - expect).abs() < 0.03 * expect,
        "held {held} vs formula {expect}"
    );
    assert!(near(f(&b["unsupported_mm2"]), total - held, 1e-3));
    // 129.9 mm2 near the line is left: the headline says so
    assert!(f(&b["unsupported_mm2"]) > 100.0);
    assert_eq!(c["status"], json!("needs_attention"), "{c}");
    // a reach beyond the fins' distance from the line (x0 = 6.4 < 8) holds the whole strip
    let c = rig.ok("print.check", json!({"support_reach": 8}));
    let b = &c["bodies"][0]["overhang"];
    assert!(near(f(&b["unsupported_mm2"]), 0.0, 1e-6), "{b}");
    assert!(near(f(&b["supported_mm2"]), total, 1e-6));
    assert_eq!(c["status"], json!("ready"), "{c}");
    assert!(c["issues"].as_array().unwrap().is_empty(), "{c}");
}

#[test]
fn the_ears_stay_for_sharp_bottom_corners() {
    // a box on a plate: its four bottom corners (90 degrees) get ears, no fins
    let mut rig = Rig::new("flank-box");
    rig.boxed(30.0, 20.0, 10.0);
    let s = rig.full("print.support_suggest", json!({}));
    let list = s["result"]["supports"].as_array().unwrap();
    assert!(!list.is_empty());
    assert!(list.iter().all(|x| x["type"] == json!("mouse_ear")), "{s}");
}
