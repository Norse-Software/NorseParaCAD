#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The supports in the print check: what stops the print (outside the plate, touching each
//! other or another body, a raft or brim touching a body) and how much of the overhang the
//! supports reach. Expected numbers are worked out here: the T's overhang is its two wings,
//! 2 x 15 x 10 = 300 mm2; a thumbtack under a wing's middle reaches the 48-gon of radius 4
//! round its tip (`24 r^2 sin 7.5`), the rest is not reached; the pieces that are taken off a
//! triangle are convex and add up exactly.

mod common;

use std::f64::consts::TAU;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::support::geom;
use sf_print::support_check::{minus, uncovered};

fn ngon(r: f64, n: usize) -> f64 {
    0.5 * n as f64 * r * r * (TAU / n as f64).sin()
}

fn t_part(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 20}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, 20]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
}

fn issues(c: &Value) -> Vec<String> {
    c["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_square_less_a_square_is_the_ring_and_a_covered_triangle_leaves_nothing() {
    let sq = |c: f64, r: f64| {
        vec![
            [c - r, c - r],
            [c + r, c - r],
            [c + r, c + r],
            [c - r, c + r],
        ]
    };
    // 4 x 4 less the 2 x 2 in its middle: the ring, in convex pieces
    let pieces = minus(&sq(0.0, 2.0), &sq(0.0, 1.0));
    let total: f64 = pieces.iter().map(|p| geom::area(p).abs()).sum();
    assert!(near(total, 12.0, 1e-12), "{total}");
    assert!(pieces.len() <= 4);
    // with two zones overlapping: inclusion and exclusion done by the pieces
    let left = uncovered(&sq(0.0, 2.0), &[sq(-1.0, 1.0), sq(0.0, 1.0)]);
    assert!(near(left, 16.0 - (4.0 + 4.0 - 1.0), 1e-12), "{left}");
    // a zone round the whole: nothing left; no zone: all of it
    assert!(near(uncovered(&sq(0.0, 2.0), &[sq(0.0, 3.0)]), 0.0, 1e-12));
    assert!(near(uncovered(&sq(0.0, 2.0), &[]), 16.0, 1e-12));
}

#[test]
fn the_overhang_a_thumbtack_reaches_is_the_circle_round_its_tip_and_the_rest_is_a_note() {
    let mut rig = Rig::new("chk-cover");
    t_part(&mut rig);
    // no supports: the old note, the whole overhang
    let c = rig.ok("print.check", json!({}));
    let b = &c["bodies"][0];
    assert!(near(f(&b["overhang"]["area_mm2"]), 300.0, 1e-6));
    assert_eq!(b["overhang"]["supported_mm2"], Value::Null);
    assert!(b["notes"][0].as_str().unwrap().contains("needs support"));
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["ready"], json!(true), "{c}");
    let b = &c["bodies"][0];
    let held = ngon(4.0, 48);
    assert!(near(f(&b["overhang"]["supported_mm2"]), held, 1e-3), "{b}");
    assert!(near(
        f(&b["overhang"]["unsupported_mm2"]),
        300.0 - held,
        1e-3
    ));
    assert_eq!(b["overhang"]["supports"], json!(1));
    let note = b["notes"][0].as_str().unwrap();
    assert!(note.contains("no support reaches"), "{note}");
    assert!(note.contains(&format!("{:.1}", 300.0 - held)), "{note}");
    // a longer reach: the circle of 5 just fits the wing 10 wide
    let c = rig.ok("print.check", json!({"support_reach": 5}));
    assert!(near(
        f(&c["bodies"][0]["overhang"]["supported_mm2"]),
        ngon(5.0, 48),
        1e-3
    ));
    // the suggestion's fins along both wings reach all of it with a reach of 6
    rig.ok("print.support_remove", json!({"all": true}));
    rig.ok("print.support_suggest", json!({"mouse_ears": false}));
    let c = rig.ok("print.check", json!({"support_reach": 6}));
    let b = &c["bodies"][0];
    assert!(near(f(&b["overhang"]["unsupported_mm2"]), 0.0, 1e-6), "{b}");
    assert!(b["notes"][0].as_str().unwrap().contains("all its"), "{b}");
    assert_eq!(c["ready"], json!(true));
    assert_eq!(c["supports"]["made"], json!(2));
    // bad reach
    assert_eq!(
        rig.err("print.check", json!({"support_reach": -1})).0,
        "invalid_input"
    );
}

#[test]
fn supports_that_touch_leave_the_plate_or_hit_another_body_stop_the_print() {
    let mut rig = Rig::new("chk-stop");
    t_part(&mut rig);
    // two thumbtacks 3 mm apart: their feet (10 across) overlap
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [86, 100]}),
    );
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [89, 100]}),
    );
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["ready"], json!(false));
    assert_eq!(c["supports"]["touching"], json!([[1, 2]]));
    assert!(
        issues(&c)
            .iter()
            .any(|i| i.contains("Supports 1 and 2 touch")),
        "{c}"
    );
    rig.ok("print.support_remove", json!({"id": 2}));
    assert_eq!(rig.ok("print.check", json!({}))["ready"], json!(true));
    // a brim reaching off the plate: the T (and its column, which the brim goes round) from
    // y = 2, the brim 5 wide
    rig.ok("print.support_remove", json!({"all": true}));
    rig.ok("print.place", json!({"at": [100, 7]}));
    rig.ok("print.support_add", json!({"type": "brim"}));
    let c = rig.ok("print.check", json!({}));
    assert!(
        issues(&c)
            .iter()
            .any(|i| i.starts_with("Support 1 (brim") && i.contains("outside the build plate")),
        "{c}"
    );
    assert_eq!(c["ready"], json!(false));
    assert_eq!(c["supports"]["supports"][0]["outside_plate"], json!(true));
    rig.ok("print.support_remove", json!({"all": true}));
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    // another body where the thumbtack's foot is
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 3, "b": 3, "c": 3, "operation": "new", "body_name": "Block", "origin": [60, 0, 0]}),
    );
    rig.ok("print.place", json!({"body": "Block", "at": [87.5, 104]}));
    let c = rig.ok("print.check", json!({}));
    let all = issues(&c);
    assert!(
        all.iter()
            .any(|i| i.contains("Support 1 (thumbtack") && i.contains("touches the body `Block`")),
        "{all:?}"
    );
    assert_eq!(
        c["supports"]["supports"][0]["touches_bodies"],
        json!(["Block"])
    );
}

#[test]
fn a_raft_or_brim_that_reaches_another_body_or_off_the_plate_stops_the_print() {
    let mut rig = Rig::new("chk-raft");
    rig.boxed(20.0, 20.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 5, "b": 5, "c": 5, "operation": "new", "body_name": "Other", "origin": [60, 0, 0]}),
    );
    // 2 mm from the box: the raft's 3 mm margin reaches it
    rig.ok("print.place", json!({"body": "Other", "at": [114.5, 100]}));
    rig.ok("print.raft", json!({"body": "Solid1", "type": "anti_warp"}));
    let c = rig.ok("print.check", json!({}));
    assert!(
        issues(&c)
            .iter()
            .any(|i| i.contains("`Solid1 - Raft` touches the body `Other`")),
        "{c}"
    );
    // the body on the raft: its bottom is not an overhang
    let b = c["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["body"] == json!("Solid1"))
        .unwrap();
    assert!(near(f(&b["overhang"]["area_mm2"]), 0.0, 1e-9), "{b}");
    // moved apart: ready; moved to the plate's edge: the raft is off it
    rig.ok("print.place", json!({"body": "Other", "at": [150, 100]}));
    assert_eq!(rig.ok("print.check", json!({}))["ready"], json!(true));
    rig.ok("print.place", json!({"body": "Solid1", "at": [11, 100]}));
    let c = rig.ok("print.check", json!({}));
    assert!(
        issues(&c)
            .iter()
            .any(|i| i.contains("`Solid1 - Raft` reaches outside the build plate")),
        "{c}"
    );
}
