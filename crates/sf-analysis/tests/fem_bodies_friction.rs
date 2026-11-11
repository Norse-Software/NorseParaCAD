#![allow(clippy::unwrap_used, clippy::expect_used)]
//! All the bodies of a part checked together, third part (F17.6): Coulomb friction between them,
//! against hand calculations written here:
//!
//! * a block 10 x 10 x 5 on a bar 10 x 10 x 50 (held at its bottom), pressed by 10 MPa on its
//!   top (`N = 1000 N`) and pulled sideways by `T = 100 N` there: the block is held only through
//!   the joint, so the joint carries `T` along the faces and `N` across them, friction carries
//!   all of `T` (below its limit `mu N = 300 N`, so it sticks). Pulled by 500 N (above the limit)
//!   there is no static equilibrium: `not_held`, with a hint about friction.
//!
//! The tests that mesh skip (and say `SKIPPED`) when the mesher library is not there;
//! `SF_NETGEN_REQUIRE=1` makes that a failure. The friction law itself is checked against hand
//! calculations in `sf-fem/tests/contact_friction.rs` (stick, slip with `mu N`, layered beams
//! between frictionless and bonded).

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

fn warnings(r: &Value) -> Vec<String> {
    r["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w.as_str().map(str::to_owned))
        .collect()
}

fn len(v: &Value) -> f64 {
    (0..3).map(|k| f(&v[k]).powi(2)).sum::<f64>().sqrt()
}

#[test]
fn the_friction_contact_and_its_coefficient_are_kept_checked_and_undone() {
    let mut rig = Rig::new("bodies-friction-setup");
    rig.bar(10.0, 10.0, 50.0);
    let v = rig.ok(
        "analysis.set_options",
        json!({"contact": "friction", "contact_friction": 0.2}),
    );
    assert_eq!(v["options"]["contact"], "friction");
    assert_eq!(v["options"]["contact_friction"], json!(0.2));
    // 0 is no friction (kept: the contact is then frictionless), out of range is refused
    let v = rig.ok("analysis.set_options", json!({"contact_friction": 0}));
    assert_eq!(v["options"]["contact_friction"], json!(0.0));
    for bad in [json!(-0.1), json!(2.5), json!("much")] {
        let v = rig.run("analysis.set_options", json!({"contact_friction": bad}));
        assert_eq!(v["ok"], json!(false), "{bad}: {v}");
    }
    // undo goes back step by step
    rig.ok("session.undo", json!({}));
    let v = rig.ok("analysis.setup", json!({}));
    assert_eq!(v["options"]["contact_friction"], json!(0.2), "{v}");
    rig.ok("session.undo", json!({}));
    let v = rig.ok("analysis.setup", json!({}));
    assert!(v["options"].get("contact").is_none(), "{v}");
    assert!(v["options"].get("contact_friction").is_none(), "{v}");
}

/// A bar 10 x 10 x 50 (S235, held at its bottom) with a block 10 x 10 x 5 on it, 10 MPa on the
/// block's top and `pull` N along x there, friction contact with the default coefficient (0.3).
fn block_on_bar(label: &str, pull: f64) -> Rig {
    let mut rig = Rig::new(label);
    rig.bar(10.0, 10.0, 50.0);
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10.0, "b": 10.0, "c": 5.0, "origin": [0.0, 0.0, 50.0],
               "operation": "new"}),
    );
    rig.material("Steel S235");
    rig.support([5.0, 5.0, 0.0], "fixed");
    rig.ok(
        "analysis.add_load",
        json!({"kind": "pressure", "face": {"near": [5.0, 5.0, 55.0]}, "pressure": 10.0}),
    );
    rig.force([5.0, 5.0, 55.0], pull, [1.0, 0.0, 0.0]);
    rig.ok(
        "analysis.set_options",
        json!({"method": "fem", "mesh_size": 2.5, "contact": "friction"}),
    );
    rig
}

#[test]
fn a_block_pressed_on_a_bar_and_pulled_below_mu_n_is_held_by_friction() {
    if !mesher() {
        return;
    }
    let mut rig = block_on_bar("bodies-friction-stick", 100.0);
    let r = rig.ok("analysis.check", json!({"all_bodies": true}));
    let c = &r["contact"];
    assert_eq!(c["kind"], "friction");
    assert_eq!(c["friction"], json!(0.3));
    assert_eq!(c["settled"], json!(true), "{c}");
    let p = &c["pairs"][0];
    println!("{p}");
    // the block is held only through the joint: it carries the pull and the pressing force
    let force = &p["force_n"];
    assert!(near(f(&force[0]).abs(), 100.0, 1e-3), "{p}");
    assert!(near(f(&force[2]).abs(), 1000.0, 1e-3), "{p}");
    // friction carries the pull, below its limit mu N
    let fr = &p["friction_force_n"];
    assert!(near(f(&fr[0]).abs(), 100.0, 1e-3), "{p}");
    assert!(near(len(fr), 100.0, 1e-3), "{p}");
    assert!(near(f(&p["friction_limit_n"]), 300.0, 0.01), "{p}");
    let (stick, slip) = (
        p["sticking_points"].as_u64().unwrap(),
        p["slipping_points"].as_u64().unwrap(),
    );
    assert_eq!(stick + slip, p["pressing_points"].as_u64().unwrap(), "{p}");
    assert!(stick > 9 * (stick + slip) / 10, "{p}");
    // the report says it too
    assert!(
        r["report"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().contains("Friction (coefficient 0.300)")),
        "{}",
        r["report"]
    );
    assert!(!warnings(&r).iter().any(|w| w.contains("did not settle")));
}

#[test]
fn a_block_pulled_above_mu_n_is_not_held_and_the_hint_says_why() {
    if !mesher() {
        return;
    }
    let mut rig = block_on_bar("bodies-friction-slide", 500.0);
    let v = rig.run("analysis.check", json!({"all_bodies": true}));
    assert_eq!(v["error"]["code"], "not_held", "{v}");
    let hint = v["error"]["hint"].as_str().unwrap();
    assert!(hint.contains("friction coefficient"), "{hint}");
}
