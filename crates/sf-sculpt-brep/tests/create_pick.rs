#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `sculpt.create` on the body of a part: which body it takes when none is named, and what it
//! says when there is none or there are several.

mod common;

use common::rig::Rig;
use serde_json::json;

const NONE: &str = "No 3D body found. Extrude a sketch in 3D Model first.";

#[test]
fn a_part_with_no_body_says_so_in_plain_english() {
    let mut rig = Rig::empty();
    let e = rig.err(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}}),
    );
    assert_eq!(e["code"], "unknown_body");
    assert_eq!(e["message"], NONE);
    assert!(!e["message"].as_str().unwrap().contains("Say which body"));
}

#[test]
fn the_only_body_is_taken_without_being_named() {
    let mut rig = Rig::empty();
    rig.add_box(40.0, 30.0, 20.0, [0.0, 0.0, 0.0]);
    let made = rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 6}),
    );
    assert!(made["frame"].to_string().contains("body"), "{made}");
    let l = rig.ok("sculpt.list", json!({}));
    assert_eq!(l["sculpts"][0]["frame"]["body"], "Solid1", "{l}");
}

#[test]
fn several_bodies_are_asked_which_one_with_their_names() {
    let mut rig = Rig::empty();
    rig.add_box(40.0, 30.0, 20.0, [0.0, 0.0, 0.0]);
    rig.add_box(10.0, 10.0, 10.0, [500.0, 0.0, 0.0]);
    let e = rig.err(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}}),
    );
    assert_eq!(e["code"], "unknown_body");
    let m = e["message"].as_str().unwrap();
    assert!(m.contains("several bodies"), "{m}");
    assert!(m.contains("`body`"), "{m}");
    assert!(e["hint"].as_str().unwrap().contains("Solid"), "{e}");
}
