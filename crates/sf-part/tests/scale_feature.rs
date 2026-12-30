#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Scale and stretch: factors worked out here from the 10 x 10 x 10 box.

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
    ok(&r
        .call(
            &mut s,
            "feature.add_primitive",
            json!({"a": 10, "b": 10, "c": 10}),
        )
        .0);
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
    (a - b).abs() < 1e-5 * b.abs().max(1.0)
}

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn bbox(b: &Value) -> ([f64; 3], [f64; 3]) {
    let v = |k: &str| [0, 1, 2].map(|i| b["bbox"][k][i].as_f64().unwrap());
    (v("min"), v("max"))
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
}

#[test]
fn scale_two_one_three_gives_a_volume_of_six_thousand_and_the_matching_box() {
    let (r, mut s) = setup();
    let v = run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"mode": "axes", "sx": 2, "sy": 1, "sz": 3}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let b = &bodies(&r, &mut s)[0];
    assert!(near(b["volume"].as_f64().unwrap(), 6000.0), "{b}");
    let (lo, hi) = bbox(b);
    assert!(
        close3(lo, [0.0; 3]) && close3(hi, [20.0, 10.0, 30.0]),
        "{b}"
    );
    assert_eq!(b["faces"], json!(6));
}

#[test]
fn uniform_scale_about_a_point_keeps_the_point_fixed() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"factor": 3, "about": "point", "point": [5, 5, 5]}),
    ));
    let b = &bodies(&r, &mut s)[0];
    assert!(near(b["volume"].as_f64().unwrap(), 27000.0));
    let (lo, hi) = bbox(b);
    assert!(close3(lo, [-10.0; 3]) && close3(hi, [20.0; 3]), "{b}");
}

#[test]
fn stretching_along_z_about_the_centre_grows_the_height_both_ways() {
    let (r, mut s) = setup();
    let v = run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"mode": "stretch", "axis": "Z", "factor": 2.5, "about": "centre"}),
    );
    assert_eq!(ok(&v)["name"], json!("Stretch"));
    let b = &bodies(&r, &mut s)[0];
    assert!(near(b["volume"].as_f64().unwrap(), 2500.0));
    let (lo, hi) = bbox(b);
    // z' = 5 + 2.5 (z - 5): from -7.5 to 17.5; x and y stay
    assert!(
        close3(lo, [0.0, 0.0, -7.5]) && close3(hi, [10.0, 10.0, 17.5]),
        "{b}"
    );
}

#[test]
fn only_the_named_body_is_scaled() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 4, "b": 4, "c": 4, "origin": [50, 0, 0], "operation": "new"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"factor": 2, "body_name": "Solid2"}),
    ));
    let mut v: Vec<f64> = bodies(&r, &mut s)
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .collect();
    v.sort_by(f64::total_cmp);
    // Solid2 is scaled about the origin: 4 -> 8, so 512; Solid1 stays 1000
    assert!(near(v[0], 512.0) && near(v[1], 1000.0), "{v:?}");
}

#[test]
fn the_factor_is_a_parameter_and_the_part_follows_it() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "k", "expression": "2"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"factor": "k"}),
    ));
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        8000.0
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "k", "expression": "0.5"}),
    ));
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        125.0
    ));
}

#[test]
fn features_after_a_non_uniform_scale_still_find_and_work_on_its_flat_faces_and_edges() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"mode": "axes", "sx": 2, "sy": 1, "sz": 3}),
    ));
    // the edge along z at x = 20, y = 10 is rounded; the top face is 3 x 10 x 20 up
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [20, 10, 15]}], "radius": 1}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let cut = (1.0 - std::f64::consts::FRAC_PI_4) * 30.0;
    assert!(
        near(
            bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
            6000.0 - cut
        ),
        "{v}"
    );
    // a flat face of the scaled box is still flat for a thicken or a sketch plane
    let top = ok(&run(
        &r,
        &mut s,
        "model.faces",
        json!({"where": {"type": "plane"}}),
    ))["faces"]
        .clone();
    assert!(top.as_array().unwrap().len() >= 6, "{top}");
}

#[test]
fn a_cylinder_stretched_along_its_axis_keeps_its_exact_volume() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 10}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"mode": "stretch", "axis": "Z", "factor": 2.5}),
    ));
    let want = std::f64::consts::PI * 9.0 * 10.0 * 2.5;
    let got = bodies(&r, &mut s)[0]["volume"].as_f64().unwrap();
    assert!(near(got, want), "{got} vs {want}");
}

#[test]
fn zero_negative_or_unknown_factors_are_refused_in_plain_words() {
    let (r, mut s) = setup();
    for (args, word) in [
        (json!({"factor": 0}), "above zero"),
        (json!({"factor": -2}), "mirror"),
        (json!({"mode": "axes", "sx": 2, "sy": 0}), "above zero"),
        (json!({"mode": "stretch", "axis": "W"}), "X, Y or Z"),
        (json!({"about": "point"}), "point"),
    ] {
        let v = run(&r, &mut s, "feature.add_scale", args);
        assert!(v.to_string().contains(word), "{word}: {v}");
    }
    // the part is unchanged by the refused ones
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        1000.0
    ));
}

#[test]
fn stretching_along_x_or_y_changes_only_that_direction_and_without_a_name_every_body_is_scaled() {
    for (axis, hi) in [("X", [30.0, 10.0, 10.0]), ("Y", [10.0, 30.0, 10.0])] {
        let (r, mut s) = setup();
        ok(&run(
            &r,
            &mut s,
            "feature.add_primitive",
            json!({"a": 4, "b": 4, "c": 4, "origin": [50, 0, 0], "operation": "new"}),
        ));
        ok(&run(
            &r,
            &mut s,
            "feature.add_scale",
            json!({"mode": "stretch", "axis": axis, "factor": 3}),
        ));
        let all = bodies(&r, &mut s);
        assert_eq!(all.len(), 2);
        let (lo, top) = bbox(&all[0]);
        assert!(
            close3(lo, [0.0; 3]) && close3(top, hi),
            "{axis}: {}",
            all[0]
        );
        // the second body was scaled too: 4 x 4 x 4 becomes 12 x 4 x 4 (or 4 x 12 x 4) in volume 4 * 4 * 12
        assert!(
            near(all[1]["volume"].as_f64().unwrap(), 4.0 * 4.0 * 12.0),
            "{axis}: {}",
            all[1]
        );
    }
}

// ------------------------------------------------------------------ stretch with a limit

#[test]
fn a_stretch_with_a_limit_stretches_only_the_material_beyond_it() {
    // 10 x 10 x 10, limit z = 4, factor 3 above: 4 stays, the 6 above becomes 18
    let (r, mut s) = setup();
    let v = run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"mode": "stretch", "axis": "Z", "factor": 3, "limit": 4}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let b = &bodies(&r, &mut s)[0];
    assert!(
        near(b["volume"].as_f64().unwrap(), 100.0 * (4.0 + 18.0)),
        "{b}"
    );
    let (lo, hi) = bbox(b);
    assert!(
        close3(lo, [0.0; 3]) && close3(hi, [10.0, 10.0, 22.0]),
        "{b}"
    );
    // the seam at the limit is not left behind as an extra face
    assert_eq!(b["faces"], json!(6), "{b}");

    // below: limit z = 6, factor 2 on the 6 below it, which grow downwards from the limit
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"mode": "stretch", "axis": "Z", "factor": 2, "limit": 6, "limit_side": "below"}),
    ));
    let b = &bodies(&r, &mut s)[0];
    assert!(
        near(b["volume"].as_f64().unwrap(), 100.0 * (12.0 + 4.0)),
        "{b}"
    );
    let (lo, hi) = bbox(b);
    assert!(
        close3(lo, [0.0, 0.0, -6.0]) && close3(hi, [10.0, 10.0, 10.0]),
        "{b}"
    );
}

#[test]
fn a_limited_stretch_keeps_what_lies_before_the_limit_as_it_was() {
    // a 20 x 20 x 5 plate with a round boss (r 4, 10 high) on it; stretching above z = 10 (half
    // way up the boss) by 2 makes the boss 5 + 10 = 15 high but leaves its radius alone
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 20, "b": 20, "c": 5}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 4, "b": 10, "origin": [10, 10, 5]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"mode": "stretch", "axis": "Z", "factor": 2, "limit": 10}),
    ));
    let b = &bodies(&r, &mut s)[0];
    let want = 20.0 * 20.0 * 5.0 + std::f64::consts::PI * 16.0 * (5.0 + 5.0 * 2.0);
    assert!(near(b["volume"].as_f64().unwrap(), want), "{want} {b}");
    let (lo, hi) = bbox(b);
    assert!(
        close3(lo, [0.0; 3]) && close3(hi, [20.0, 20.0, 20.0]),
        "{b}"
    );
}

#[test]
fn the_limit_can_be_a_parameter_and_the_part_follows_it() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "cut_at", "expression": "4"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_scale",
        json!({"mode": "stretch", "axis": "Z", "factor": 3, "limit": "cut_at"}),
    ));
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        2200.0
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "cut_at", "expression": "7"}),
    ));
    // 7 stays, the 3 above becomes 9
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        1600.0
    ));
}

#[test]
fn a_limit_that_leaves_nothing_to_stretch_or_does_not_fit_the_mode_is_refused() {
    let (r, mut s) = setup();
    for (args, word) in [
        (
            json!({"mode": "stretch", "axis": "Z", "factor": 2, "limit": 10}),
            "nothing would be stretched",
        ),
        (
            json!({"mode": "stretch", "axis": "Z", "factor": 2, "limit": 0, "limit_side": "below"}),
            "nothing would be stretched",
        ),
        (json!({"factor": 2, "limit": 4}), "stretch mode only"),
        (
            json!({"mode": "stretch", "factor": 2, "limit": 4, "limit_side": "left"}),
            "above or below",
        ),
    ] {
        let v = run(&r, &mut s, "feature.add_scale", args);
        assert!(v.to_string().contains(word), "{word}: {v}");
    }
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        1000.0
    ));
}
