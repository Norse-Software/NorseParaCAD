#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rib: an open profile given a thickness and carried on to the body. The body is a floor with
//! two walls and a gap of 20 between them; the volumes are worked out here from those sizes.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    r.call(&mut s, "part.new", json!({}));
    // floor x 0..60, y 0..20, z 0..h (h = 5); walls 20 wide and 20 high at both ends
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "5"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 60, "b": 20, "c": "h"}),
    ));
    for x in [0, 40] {
        ok(&run(
            &r,
            &mut s,
            "feature.add_primitive",
            json!({"a": 20, "b": 20, "c": 20, "origin": [x, 0, 0]}),
        ));
    }
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

/// A sketch on the XZ plane (u = x, v = z) with one line.
fn line_sketch(r: &CommandRegistry, s: &mut Session, from: [f64; 2], to: [f64; 2]) -> i64 {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "XZ"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_line",
        json!({"sketch": sk, "from": from, "to": to}),
    ));
    sk
}

const BASE: f64 = 60.0 * 20.0 * 5.0 + 2.0 * 20.0 * 20.0 * 15.0;

#[test]
fn a_rib_across_the_gap_fills_thickness_times_gap_times_height() {
    let (r, mut s) = setup();
    assert!(near(volume(&r, &mut s), BASE));
    let sk = line_sketch(&r, &mut s, [20.0, 12.0], [40.0, 12.0]);
    // 2 thick towards +y (the XZ sketch's normal is -y), the gap 20 wide, from z = 5 to 12
    let v = run(
        &r,
        &mut s,
        "feature.add_rib",
        json!({"sketch_id": sk, "thickness": 2, "placement": "reverse"}),
    );
    assert!(near(volume(&r, &mut s), BASE + 2.0 * 20.0 * 7.0), "{v}");
    let bodies = ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"].clone();
    assert_eq!(bodies.as_array().unwrap().len(), 1, "joined to the body");
}

#[test]
fn mid_plane_flush_and_the_other_side_put_the_web_on_the_chosen_side_of_the_sketch_plane() {
    // a sketch plane in the middle of the part, y = 10, its normal pointing to -y; the web is in
    // the gap, so the volume is the same and the box of the web says where the thickness went
    for (placement, y0, y1) in [
        ("symmetric", 9.0, 11.0),
        ("normal", 8.0, 10.0),
        ("reverse", 10.0, 12.0),
    ] {
        let (r, mut s) = setup();
        ok(&run(
            &r,
            &mut s,
            "feature.add_workplane",
            json!({"base": "XZ", "offset": -10}),
        ));
        let sk = ok(&run(
            &r,
            &mut s,
            "sketch.new",
            json!({"plane": "Work Plane"}),
        ))["sketch"]
            .as_i64()
            .unwrap();
        ok(&run(
            &r,
            &mut s,
            "sketch.add_line",
            json!({"sketch": sk, "from": [20, 12], "to": [40, 12]}),
        ));
        ok(&run(
            &r,
            &mut s,
            "feature.add_rib",
            json!({"sketch_id": sk, "thickness": 2, "placement": placement}),
        ));
        assert!(
            near(volume(&r, &mut s), BASE + 2.0 * 20.0 * 7.0),
            "{placement}"
        );
        // the web's two big faces face each other 2 apart, at y0 and y1, in the middle of the gap
        let faces = ok(&run(&r, &mut s, "model.faces", json!({})))["faces"].clone();
        let at = |y: f64| {
            faces.as_array().unwrap().iter().any(|f| {
                let c = &f["centre"];
                (c[1].as_f64().unwrap() - y).abs() < 1e-6
                    && (c[0].as_f64().unwrap() - 30.0).abs() < 1e-6
                    && (c[2].as_f64().unwrap() - 8.5).abs() < 1e-6
            })
        };
        assert!(at(y0) && at(y1), "{placement}: {faces}");
    }
}

#[test]
fn the_rib_follows_a_parameter_of_the_floor() {
    let (r, mut s) = setup();
    let sk = line_sketch(&r, &mut s, [20.0, 12.0], [40.0, 12.0]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_rib",
        json!({"sketch_id": sk, "thickness": 3, "placement": "reverse"}),
    ));
    assert!(near(volume(&r, &mut s), BASE + 3.0 * 20.0 * 7.0));
    // a taller floor leaves a shorter web
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "8"}),
    ));
    let want = 60.0 * 20.0 * 8.0 + 2.0 * 20.0 * 20.0 * 12.0 + 3.0 * 20.0 * 4.0;
    assert!(near(volume(&r, &mut s), want), "{}", volume(&r, &mut s));
}

#[test]
fn a_fixed_distance_carries_the_ends_on_by_that_much() {
    let (r, mut s) = setup();
    let sk = line_sketch(&r, &mut s, [20.0, 12.0], [40.0, 12.0]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_rib",
        json!({"sketch_id": sk, "thickness": 2, "placement": "reverse", "extent": "distance",
               "distance": 3, "direction": "forward"}),
    ));
    // forward is normal x chord = (0,-1,0) x (1,0,0) = (0,0,1): up from z = 12 by 3
    assert!(near(volume(&r, &mut s), BASE + 2.0 * 20.0 * 3.0));
}

#[test]
fn forcing_the_direction_away_from_the_body_is_refused_in_plain_words() {
    let (r, mut s) = setup();
    let sk = line_sketch(&r, &mut s, [20.0, 12.0], [40.0, 12.0]);
    let v = run(
        &r,
        &mut s,
        "feature.add_rib",
        json!({"sketch_id": sk, "thickness": 2, "placement": "reverse", "direction": "forward"}),
    );
    // the feature is added but does not build, and says why
    let text = v.to_string();
    assert!(text.contains("do not meet the body"), "{text}");
}

#[test]
fn a_closed_loop_is_not_a_profile_for_a_rib() {
    let (r, mut s) = setup();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XZ"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [22, 8], "corner2": [30, 12]}),
    ));
    let v = run(&r, &mut s, "feature.add_rib", json!({"sketch_id": sk}));
    assert!(v.to_string().contains("open chain"), "{v}");
}

#[test]
fn the_rib_is_saved_with_the_part_and_listed_with_its_fields() {
    let (r, mut s) = setup();
    let sk = line_sketch(&r, &mut s, [20.0, 12.0], [40.0, 12.0]);
    let v = run(
        &r,
        &mut s,
        "feature.add_rib",
        json!({"sketch_id": sk, "thickness": 2, "placement": "reverse"}),
    );
    let id = ok(&v)["feature"].as_i64().unwrap();
    let got = ok(&run(&r, &mut s, "feature.get", json!({"feature": id})))["feature"].clone();
    assert_eq!(got["type"], json!("rib"));
    assert_eq!(got["placement"], json!("reverse"));
    // edited through the command
    let u = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"thickness": 4}}),
    );
    assert!(
        near(volume(&r, &mut s), BASE + 4.0 * 20.0 * 7.0),
        "{u} {}",
        volume(&r, &mut s)
    );
}

/// A rib drawn from a hub's surface down to a plate, as on a bearing housing: the profile starts
/// on the cylinder of radius 45 in the sketch plane (at x = 45), but across the web's 8 mm the
/// cylinder curves away from that plane (to x = 44.82 at y = +-4). The end is carried on into the
/// hub, so the web meets the cylinder along a clean curve: no face of the part is a sliver (the
/// end alone left a face of about 0.6 mm2, zero wide where the line touches the cylinder), and
/// the web added holds at least the volume of its triangle in the sketch (23 x 32 / 2 x 8) and at
/// most that and the gap between the plane x = 45 and the cylinder that it fills too (under
/// 0.2 mm deep, 8 wide and 40 high).
#[test]
fn a_rib_from_a_hub_meets_the_cylinder_without_a_sliver_face() {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    r.call(&mut s, "part.new", json!({}));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 160, "b": 160, "c": 14, "origin": [-80, -80, 0]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 45, "b": 46, "origin": [0, 0, 14]}),
    ));
    let before = volume(&r, &mut s);
    let sk = line_sketch(&r, &mut s, [45.0, 46.0], [68.0, 14.0]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_rib",
        json!({"sketch_id": sk, "thickness": 8}),
    ));
    let added = volume(&r, &mut s) - before;
    let web = 0.5 * 23.0 * 32.0 * 8.0;
    assert!(
        added >= web - 1e-6 && added < web + 0.2 * 8.0 * 40.0,
        "{added} against {web}"
    );
    let faces = ok(&run(&r, &mut s, "model.faces", json!({})))["faces"].clone();
    for f in faces.as_array().unwrap() {
        assert!(f["area"].as_f64().unwrap() > 1.0, "a sliver face: {f}");
    }
}
