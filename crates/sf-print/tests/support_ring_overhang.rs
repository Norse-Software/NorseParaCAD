#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A flange with a spigot under it and a bore through both: its underside is a ring of overhang
//! round open air. The suggestion used to take it for a bridge with walls on both sides, put one
//! block on the middle of it (where nothing is over it), failed to anchor it and said nothing;
//! the check's `max_angle_deg` also gave the limit (45) where the steepest face was meant (90).
//! The expected numbers are worked out here from the sizes.

mod common;

use std::f64::consts::PI;

use common::{Rig, f};
use serde_json::{Value, json};

/// Spigot radius 20 and 4 mm high under a flange of radius 40 and 8 mm; a bore of radius 10
/// through both. The ring r 20..40 of the flange's underside is 4 mm over the plate.
fn flange(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 20, "b": 4, "origin": [0, 0, 0]}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 40, "b": 8, "origin": [0, 0, 4]}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 30, "origin": [0, 0, -5], "operation": "cut"}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
}

fn overhang(rig: &mut Rig) -> Value {
    rig.ok("print.check", json!({}))["bodies"][0]["overhang"].clone()
}

#[test]
fn the_check_gives_the_steepest_overhang_face_not_the_limit() {
    let mut rig = Rig::new("ring-angle");
    flange(&mut rig);
    let o = overhang(&mut rig);
    // the ring is a flat ceiling: 90 degrees from the vertical; the limit is the default 45
    assert!((f(&o["max_angle_deg"]) - 90.0).abs() < 1e-6, "{o}");
    assert_eq!(o["limit_angle_deg"], json!(45.0), "{o}");
    let ring = PI * (40.0 * 40.0 - 20.0 * 20.0);
    assert!((f(&o["area_mm2"]) - ring).abs() < 0.02 * ring, "{o}");
    // nothing overhangs on a plain box: no angle
    rig.boxed(10.0, 10.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
    assert_eq!(overhang(&mut rig)["max_angle_deg"], Value::Null);
}

#[test]
fn a_ring_of_overhang_gets_supports_under_the_ring_and_none_over_the_opening() {
    let mut rig = Rig::new("ring-suggest");
    flange(&mut rig);
    let v = rig.ok("print.support_suggest", json!({"mouse_ears": false}));
    assert!(v["count"].as_u64().unwrap() >= 8, "{v}");
    // every support stands under the ring (radius 20..40 from the axis, a little in from both
    // edges for the foot), never in the bore or the spigot
    for s in v["supports"].as_array().unwrap() {
        let at = &s["at"];
        let r = ((f(&at[0]) - 100.0).powi(2) + (f(&at[1]) - 100.0).powi(2)).sqrt();
        assert!(r > 19.0 && r < 41.0, "support at radius {r}: {s}");
    }
    // and they hold most of the ring
    let c = rig.ok("print.check", json!({}));
    let o = &c["bodies"][0]["overhang"];
    let held = f(&o["supported_mm2"]);
    assert!(held > 0.5 * f(&o["area_mm2"]), "{o}");
}
