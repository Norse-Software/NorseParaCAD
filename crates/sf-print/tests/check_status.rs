#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The headline of `print.check`: `ready`, `needs_attention` or `stopped`. Worked-out numbers:
//! the T part's overhang is its two wings, 2 x 15 x 10 = 300 mm2; a box a x b x c turned 30
//! degrees about X hangs by its bottom a b; the attention threshold is 1.0 mm2.

mod common;

use common::{Rig, f, near};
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

fn texts(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_box_lying_flat_is_ready_with_nothing_to_warn_about() {
    let mut rig = Rig::new("status-ready");
    rig.boxed(10.0, 20.0, 30.0);
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["status"], json!("ready"), "{c}");
    assert_eq!(c["ready"], json!(true));
    assert!(texts(&c["attention"]).is_empty());
}

#[test]
fn overhang_nobody_holds_needs_attention_but_does_not_stop_the_print() {
    let mut rig = Rig::new("status-overhang");
    t_part(&mut rig);
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["status"], json!("needs_attention"), "{c}");
    // nothing blocks the print: `ready` keeps its old meaning
    assert_eq!(c["ready"], json!(true));
    assert!(texts(&c["issues"]).is_empty());
    let a = texts(&c["attention"]);
    assert_eq!(a.len(), 1, "{a:?}");
    assert!(a[0].contains("300.0 mm2 of overhang"), "{a:?}");
    // a thumbtack under a wing holds only its circle: 250 mm2 or so are left
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["status"], json!("needs_attention"), "{c}");
    let left = f(&c["bodies"][0]["overhang"]["unsupported_mm2"]);
    assert!(left > 240.0 && left < 260.0, "{left}");
    assert!(texts(&c["attention"])[0].contains(&format!("{left:.1} mm2")));
    // fins along both wings with a reach of 6 hold all of it: ready
    rig.ok("print.support_remove", json!({"all": true}));
    rig.ok("print.support_suggest", json!({"mouse_ears": false}));
    let c = rig.ok("print.check", json!({"support_reach": 6}));
    assert_eq!(c["status"], json!("ready"), "{c}");
    assert!(texts(&c["attention"]).is_empty());
}

#[test]
fn the_threshold_is_one_square_millimetre_of_overhang() {
    // a 1.2 x 0.8 x 10 box turned 30 degrees about X hangs by its bottom: 0.96 mm2 (a note
    // only); 1.3 x 0.8 gives 1.04 mm2 (attention). The walls (0.8 mm) pass min_wall 0.5.
    for (a, area, status) in [(1.2, 0.96, "ready"), (1.3, 1.04, "needs_attention")] {
        let mut rig = Rig::new("status-threshold");
        rig.boxed(a, 0.8, 10.0);
        rig.ok("print.orient", json!({"set": [30, 0, 0]}));
        let c = rig.ok("print.check", json!({"min_wall": 0.5}));
        assert!(near(f(&c["bodies"][0]["overhang"]["area_mm2"]), area, 1e-6));
        assert_eq!(c["status"], json!(status), "a = {a}: {c}");
    }
}

#[test]
fn a_thin_wall_needs_attention() {
    // 30 x 20 x 0.8 mm plate: both big faces are thin, 2 x 30 x 20 = 1200 mm2
    let mut rig = Rig::new("status-thin");
    rig.boxed(30.0, 20.0, 0.8);
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["status"], json!("needs_attention"), "{c}");
    let a = texts(&c["attention"]);
    assert!(
        a[0].contains("1200.0 mm2 of wall thinner than 1.2 mm"),
        "{a:?}"
    );
    // with a limit of 0.5 mm it is fine
    assert_eq!(
        rig.ok("print.check", json!({"min_wall": 0.5}))["status"],
        json!("ready")
    );
}

#[test]
fn a_blocker_wins_over_attention() {
    let mut rig = Rig::new("status-stopped");
    t_part(&mut rig);
    // the T has overhang (attention); two thumbtacks 3 mm apart touch (a blocker)
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [86, 100]}),
    );
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [89, 100]}),
    );
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["status"], json!("stopped"), "{c}");
    assert_eq!(c["ready"], json!(false));
    assert!(!texts(&c["issues"]).is_empty());
    assert!(
        !texts(&c["attention"]).is_empty(),
        "attention is still listed"
    );
}

#[test]
fn supports_that_were_not_made_need_attention() {
    let mut rig = Rig::new("status-notmade");
    rig.boxed(10.0, 10.0, 10.0);
    // a mouse ear on a bottom corner of the box (centred on the plate), then the box is turned
    // 30 degrees about X and Y so it stands on one corner only: the ear's corner is in the air
    let p = rig.ok("print.get", json!({}));
    let fp = &p["bodies"][0]["footprint"];
    let (x, y) = (f(&fp["min"][0]), f(&fp["min"][1]));
    rig.ok(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [x, y]}),
    );
    assert_eq!(rig.ok("print.check", json!({}))["status"], json!("ready"));
    rig.ok("print.orient", json!({"set": [30, 30, 0]}));
    let c = rig.ok("print.check", json!({}));
    assert!(
        f(&c["supports"]["count"]) > f(&c["supports"]["made"]),
        "{}",
        c["supports"]
    );
    assert_eq!(c["status"], json!("needs_attention"), "{c}");
    assert!(
        texts(&c["attention"])
            .iter()
            .any(|t| t.contains("1 of 1 supports were not made")),
        "{c}"
    );
}
