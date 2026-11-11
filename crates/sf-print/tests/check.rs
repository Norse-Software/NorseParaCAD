#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `print.check` against formulas: the overhang of a box depends on how it is turned on the
//! plate, a thin plate is found thin, and bodies off the plate or on top of each other are
//! issues.
//!
//! A box a x b x c turned by t about X: its bottom face (area a b, normal -Z) points down at t
//! from straight down, its front face (area a c, normal -Y) at 90 - t. A face needs support when
//! its normal is within 90 - limit degrees of straight down (limit from the vertical), so with
//! the 45 degree limit the bottom needs it for t < 45 and the front for t > 45.

mod common;

use common::{Rig, f, near};
use serde_json::json;

fn overhang(rig: &mut Rig, args: serde_json::Value) -> f64 {
    let c = rig.ok("print.check", args);
    f(&c["bodies"][0]["overhang"]["area_mm2"])
}

#[test]
fn the_overhang_of_a_box_follows_its_turn_on_the_plate() {
    let (a, b, c) = (10.0, 20.0, 30.0);
    let mut rig = Rig::new("overhang");
    rig.boxed(a, b, c);
    // as modelled the bottom rests on the plate: no overhang
    let r = rig.ok("print.check", json!({}));
    assert_eq!(r["ready"], json!(true), "{r}");
    let body = &r["bodies"][0];
    assert!(near(f(&body["overhang"]["area_mm2"]), 0.0, 1e-9));
    assert_eq!(body["watertight"], json!(true));
    assert!(near(f(&body["volume_mm3"]), a * b * c, 1e-6));
    assert!(near(f(&body["wall_thickness"]["min_mm"]), a, 1e-6));
    assert_eq!(body["wall_thickness"]["thin_triangles"], json!(0));
    // 30 degrees: the bottom (a b) hangs, the front does not
    rig.ok("print.orient", json!({"set": [30, 0, 0]}));
    assert!(near(overhang(&mut rig, json!({})), a * b, 1e-6));
    // 60 degrees: the front (a c) hangs, the bottom does not
    rig.ok("print.orient", json!({"set": [60, 0, 0]}));
    assert!(near(overhang(&mut rig, json!({})), a * c, 1e-6));
    // 45 degrees with a 40 degree limit: both (cos 45 > cos 50)
    rig.ok("print.orient", json!({"set": [45, 0, 0]}));
    assert!(near(
        overhang(&mut rig, json!({"max_overhang_angle": 40})),
        a * b + a * c,
        1e-6
    ));
    // and with a 50 degree limit neither (cos 45 < cos 40)
    assert!(near(
        overhang(&mut rig, json!({"max_overhang_angle": 50})),
        0.0,
        1e-9
    ));
    // laid flat on the front face, nothing hangs and the front rests on the plate
    let r = rig.ok("print.check", json!({"max_overhang_angle": 40}));
    let lowest = &r["bodies"][0]["overhang"]["lowest_at"];
    assert!(f(&lowest[2]) > 0.0);
    rig.ok("print.orient", json!({"reset": true}));
    rig.ok("print.orient", json!({"face": {"near": [5.0, 0.0, 15.0]}}));
    assert!(near(overhang(&mut rig, json!({})), 0.0, 1e-9));
    // the upside-down box has its top, now the bottom, on the plate: still none
    rig.ok("print.orient", json!({"set": [180, 0, 0]}));
    assert!(near(overhang(&mut rig, json!({})), 0.0, 1e-9));
    // a 45 degree turn about the vertical changes nothing
    rig.ok("print.orient", json!({"set": [0, 0, 45]}));
    assert!(near(overhang(&mut rig, json!({})), 0.0, 1e-9));
}

#[test]
fn a_thin_plate_is_found_thin_at_its_thickness() {
    let t = 0.8;
    let mut rig = Rig::new("thin");
    rig.boxed(30.0, 20.0, t);
    let r = rig.ok("print.check", json!({}));
    let w = &r["bodies"][0]["wall_thickness"];
    assert!(near(f(&w["min_mm"]), t, 1e-6), "{w}");
    // the two big faces are thin: 2 x 30 x 20
    assert!(near(f(&w["thin_area_mm2"]), 2.0 * 30.0 * 20.0, 1e-6), "{w}");
    assert!(
        r["bodies"][0]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("thinner than 1.2 mm"))
    );
    // a thin wall is a note, not an issue
    assert_eq!(r["ready"], json!(true));
    // with a lower limit it is not thin
    let r = rig.ok("print.check", json!({"min_wall": 0.5}));
    assert_eq!(r["bodies"][0]["wall_thickness"]["thin_triangles"], json!(0));
    assert!(r["bodies"][0]["wall_thickness"]["thinnest_at"].is_null());
}

#[test]
fn bodies_off_the_plate_too_tall_or_on_top_of_each_other_are_issues() {
    let mut rig = Rig::new("plate");
    rig.boxed(10.0, 10.0, 30.0);
    rig.add_box("Two", 10.0, 10.0, 10.0, [50.0, 0.0, 0.0]);
    let r = rig.ok("print.check", json!({}));
    assert_eq!(r["ready"], json!(true), "{r}");
    assert_eq!(r["overlaps"], json!([]));
    // the footprint of Two around (0, 0) reaches outside the plate
    rig.ok("print.place", json!({"body": "Two", "at": [0, 0]}));
    let r = rig.ok("print.check", json!({}));
    assert_eq!(r["ready"], json!(false));
    assert_eq!(Rig::body(&r, "Two")["on_plate"], json!(false));
    // exactly against the corner is inside
    rig.ok("print.place", json!({"body": "Two", "at": [5, 5]}));
    let r = rig.ok("print.check", json!({}));
    assert_eq!(Rig::body(&r, "Two")["on_plate"], json!(true));
    // a plate lower than the 30 mm box
    rig.ok("print.set_plate", json!({"height": 29.9}));
    let r = rig.ok("print.check", json!({}));
    assert_eq!(r["ready"], json!(false));
    let first = r["bodies"][0]["body"].as_str().unwrap().to_owned();
    assert_eq!(Rig::body(&r, &first)["on_plate"], json!(false));
    rig.ok("print.set_plate", json!({"height": 30}));
    // both in one place: they overlap
    rig.ok("print.place", json!({"body": first, "at": [100, 100]}));
    rig.ok("print.place", json!({"body": "Two", "at": [104, 100]}));
    let r = rig.ok("print.check", json!({}));
    assert_eq!(r["ready"], json!(false));
    assert_eq!(r["overlaps"], json!([[first, "Two"]]));
    // side by side, touching, they do not
    rig.ok("print.place", json!({"body": "Two", "at": [110, 100]}));
    let r = rig.ok("print.check", json!({}));
    assert_eq!(r["overlaps"], json!([]));
    assert_eq!(r["ready"], json!(true));
    // a body left off the plate is not checked
    rig.ok("print.place", json!({"body": "Two", "include": false}));
    let r = rig.ok("print.check", json!({}));
    assert_eq!(r["bodies"].as_array().unwrap().len(), 1);
    rig.ok("print.place", json!({"body": first, "include": false}));
    assert_eq!(rig.err("print.check", json!({})).0, "nothing_on_plate");
}

#[test]
fn a_support_body_reports_its_overhang_but_gets_no_note_for_it() {
    let mut rig = Rig::new("support");
    rig.boxed(10.0, 20.0, 30.0);
    rig.ok("print.orient", json!({"set": [30, 0, 0]}));
    let r = rig.ok("print.check", json!({}));
    assert!(!r["bodies"][0]["notes"].as_array().unwrap().is_empty());
    rig.ok("print.set_role", json!({"role": "support"}));
    let r = rig.ok("print.check", json!({}));
    assert!(near(
        f(&r["bodies"][0]["overhang"]["area_mm2"]),
        200.0,
        1e-6
    ));
    assert!(r["bodies"][0]["notes"].as_array().unwrap().is_empty());
    assert_eq!(
        rig.err("print.check", json!({"max_overhang_angle": 91})).0,
        "invalid_input"
    );
    assert_eq!(
        rig.err("print.check", json!({"min_wall": 0})).0,
        "invalid_input"
    );
}
