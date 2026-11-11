#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The dry run behind the ghost (`preview: true` on `print.support_add`, `print.support_move`
//! and `print.support_set`): the answer is the support as it would be made, with its triangles,
//! and nothing is stored, so there is no undo step either. Expected numbers are worked out here
//! on the T of `support_draw.rs` (the model is moved by (95, 95, 0), the wings' undersides are
//! level at z = 20): a thumbtack under (85, 100) has its tip at 19.8 over (-10, 5) as modelled,
//! and a fin turned to 90 degrees runs along +Y.

mod common;

use common::{Rig, f};
use serde_json::{Value, json};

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

fn top_of(m: &Value) -> f64 {
    m["positions"]
        .as_array()
        .unwrap()
        .chunks(3)
        .map(|c| f(&c[2]))
        .fold(f64::MIN, f64::max)
}

#[test]
fn a_dry_run_answers_with_the_mesh_and_stores_nothing() {
    let mut rig = Rig::new("sup-preview");
    t_part(&mut rig);
    let r = rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "near": [-10, 5, 20], "preview": true}),
    );
    assert_eq!(r["preview"], json!(true));
    let s = &r["supports"][0];
    assert!((f(&s["top"]) - 19.8).abs() < 1e-9, "{s}");
    assert!((top_of(&s["mesh"]) - 19.8).abs() < 1e-4);
    assert_eq!(s["at"], json!([85.0, 100.0]));
    // the recipe has no support
    let l = rig.ok("print.support_list", json!({}));
    assert_eq!(l["count"], json!(0), "{l}");
    // the same without the flag keeps it
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "near": [-10, 5, 20]}),
    );
    assert_eq!(rig.ok("print.support_list", json!({}))["count"], json!(1));
    // a dry run of a move and of a size: answered, the stored support unchanged
    let m = rig.ok(
        "print.support_move",
        json!({"id": 1, "by": [3, 0], "preview": true}),
    );
    assert_eq!(m["supports"][0]["at"], json!([88.0, 100.0]));
    let z = rig.ok(
        "print.support_set",
        json!({"id": 1, "foot_diameter": 12, "preview": true}),
    );
    assert!((f(&z["supports"][0]["sizes"]["foot_diameter"]) - 12.0).abs() < 1e-9);
    assert!(z["supports"][0]["mesh"]["positions"].is_array());
    let l = rig.ok("print.support_list", json!({}));
    assert_eq!(l["supports"][0]["at"], json!([85.0, 100.0]));
    assert!((f(&l["supports"][0]["sizes"]["foot_diameter"]) - 10.0).abs() < 1e-9);
    // nothing of the dry runs is an undo step: one undo takes the added support away
    rig.ok("session.undo", json!({}));
    assert_eq!(rig.ok("print.support_list", json!({}))["count"], json!(0));
}

#[test]
fn a_fin_reports_its_direction_on_the_plate_and_a_dry_run_turns_it() {
    let mut rig = Rig::new("sup-preview-fin");
    t_part(&mut rig);
    rig.ok(
        "print.support_add",
        json!({"type": "shark_fin", "near": [-8, 5, 20], "angle": 0}),
    );
    let l = rig.ok("print.support_list", json!({}));
    assert!(f(&l["supports"][0]["angle"]).abs() < 1e-9);
    let r = rig.ok(
        "print.support_move",
        json!({"id": 1, "angle": 90, "preview": true}),
    );
    let s = &r["supports"][0];
    assert!((f(&s["angle"]) - 90.0).abs() < 1e-9, "{s}");
    assert!(f(&s["along"][0]).abs() < 1e-9 && (f(&s["along"][1]) - 1.0).abs() < 1e-9);
    // stored: still along +X
    let l = rig.ok("print.support_list", json!({}));
    assert!(f(&l["supports"][0]["angle"]).abs() < 1e-9);
    // for real
    rig.ok("print.support_move", json!({"id": 1, "angle": 90}));
    let l = rig.ok("print.support_list", json!({}));
    assert!((f(&l["supports"][0]["angle"]) - 90.0).abs() < 1e-9);
}
