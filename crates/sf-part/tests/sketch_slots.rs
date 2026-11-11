#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The slot variants and the welded centres of ellipses and slots, as the commands give them
//! (tester feedback, 8 Nov 2026). The numbers of degrees of freedom are counted here by hand:
//! a straight slot has 5 (two centres and a width), a bent one 6 (the centre, two radii and where
//! it starts and ends); a centre that is the origin takes 2 away; an ellipse has 5 (centre,
//! major axis end, minor radius) and 3 when its centre is the origin. Areas are worked out from
//! the shapes (a straight slot is `L w + pi w^2 / 4`, a bent one `R w a + pi w^2 / 4`).

use std::f64::consts::PI;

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
    assert_eq!(r.call(&mut s, "part.new", json!({})).0["ok"], json!(true));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn dof(v: &Value) -> u64 {
    v["result"]["status"]["degrees_of_freedom"]
        .as_u64()
        .unwrap()
}

fn new_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(r, s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap()
}

fn draw(r: &CommandRegistry, s: &mut Session, name: &str, mut args: Value) -> Value {
    let sk = new_sketch(r, s);
    args["sketch"] = json!(sk);
    let mut v = run(r, s, name, args);
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["sketch_id"] = json!(sk);
    v
}

/// The areas of the closed regions of a sketch.
fn regions(r: &CommandRegistry, s: &mut Session, sk: i64) -> Vec<f64> {
    ok(&run(r, s, "part.regions", json!({"sketch": sk})))["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["area"].as_f64().unwrap())
        .collect()
}

fn has_area(areas: &[f64], want: f64) -> bool {
    areas
        .iter()
        .any(|a| (a - want).abs() < 1e-3 * want.max(1.0))
}

#[test]
fn each_straight_slot_kind_has_five_freedoms_and_the_right_outline() {
    let (r, mut s) = setup();
    // centre to centre: 30 between the centres, 8 across
    let v = draw(
        &r,
        &mut s,
        "sketch.add_slot",
        json!({"from": [0, 0], "to": [30, 0], "width": 8}),
    );
    assert_eq!(dof(&v), 5, "{v}");
    assert_eq!(v["result"]["construction"].as_array().unwrap().len(), 1);
    let area = 30.0 * 8.0 + PI * 16.0;
    assert!(has_area(
        &regions(&r, &mut s, v["sketch_id"].as_i64().unwrap()),
        area
    ));
    // overall: 38 end to end is the same slot (centres 4 in from each end)
    let v = draw(
        &r,
        &mut s,
        "sketch.add_slot",
        json!({"from": [0, 0], "to": [38, 0], "width": 8, "kind": "overall"}),
    );
    assert_eq!(dof(&v), 5, "{v}");
    assert!(has_area(
        &regions(&r, &mut s, v["sketch_id"].as_i64().unwrap()),
        area
    ));
    // centre point: the middle at (15, 0) and an end centre at (30, 0)
    let v = draw(
        &r,
        &mut s,
        "sketch.add_slot",
        json!({"from": [15, 0], "to": [30, 0], "width": 8, "kind": "center_point"}),
    );
    assert_eq!(dof(&v), 5, "{v}");
    assert!(has_area(
        &regions(&r, &mut s, v["sketch_id"].as_i64().unwrap()),
        area
    ));
}

#[test]
fn a_slot_kind_that_does_not_exist_and_an_overall_slot_too_short_are_refused() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    for (extra, word) in [
        (json!({"kind": "diagonal"}), "Unknown slot kind"),
        (
            json!({"kind": "overall", "width": 20}),
            "longer than it is wide",
        ),
    ] {
        let mut a = json!({"sketch": sk, "from": [0, 0], "to": [10, 0], "width": 4});
        for (k, x) in extra.as_object().unwrap() {
            a[k] = x.clone();
        }
        let v = run(&r, &mut s, "sketch.add_slot", a);
        assert_eq!(v["ok"], json!(false), "{v}");
        assert!(v.to_string().contains(word), "{v}");
    }
}

#[test]
fn a_welded_slot_on_the_origin_has_two_freedoms_fewer() {
    let (r, mut s) = setup();
    let v = draw(
        &r,
        &mut s,
        "sketch.add_slot",
        json!({"from": [0, 0], "to": [30, 0], "width": 8, "weld": true}),
    );
    // 5 - 2 for a centre that is the origin
    assert_eq!(dof(&v), 3, "{v}");
    // an overall slot with its tip on the origin: the tip is held, and its cap's centre is
    // not (tip on cap, centre on the line): 5 - 2
    let v = draw(
        &r,
        &mut s,
        "sketch.add_slot",
        json!({"from": [0, 0], "to": [38, 0], "width": 8, "kind": "overall", "weld": true}),
    );
    assert_eq!(dof(&v), 3, "{v}");
    // the middle on the origin
    let v = draw(
        &r,
        &mut s,
        "sketch.add_slot",
        json!({"from": [0, 0], "to": [15, 0], "width": 8, "kind": "center_point", "weld": true}),
    );
    assert_eq!(dof(&v), 3, "{v}");
}

#[test]
fn the_arc_slots_have_six_freedoms_and_the_area_of_the_bent_strip() {
    let (r, mut s) = setup();
    // a quarter turn of radius 20, 6 across: R w a + pi w^2 / 4 (the two round ends make a circle)
    let area = 20.0 * 6.0 * (PI / 2.0) + PI * 9.0;
    let v = draw(
        &r,
        &mut s,
        "sketch.add_arc_slot",
        json!({"center": [0, 0], "radius": 20, "start_deg": 0, "end_deg": 90, "width": 6}),
    );
    assert_eq!(dof(&v), 6, "{v}");
    assert!(has_area(
        &regions(&r, &mut s, v["sketch_id"].as_i64().unwrap()),
        area
    ));
    let d = 20.0 * 0.5f64.sqrt();
    for (start, end) in [([20, 0], [0, 20]), ([0, 20], [20, 0])] {
        let v = draw(
            &r,
            &mut s,
            "sketch.add_arc_slot_three_points",
            json!({"start": start, "through": [d, d], "end": end, "width": 6}),
        );
        assert_eq!(dof(&v), 6, "{v}");
        assert!(has_area(
            &regions(&r, &mut s, v["sketch_id"].as_i64().unwrap()),
            area
        ));
    }
    // on the origin: the centre is held
    let v = draw(
        &r,
        &mut s,
        "sketch.add_arc_slot",
        json!({"center": [0, 0], "radius": 20, "start_deg": 0, "end_deg": 90, "width": 6,
               "weld": true}),
    );
    assert_eq!(dof(&v), 4, "{v}");
}

#[test]
fn the_centre_of_an_ellipse_and_of_an_elliptic_arc_is_welded_to_the_origin() {
    let (r, mut s) = setup();
    let args = json!({"center": [0, 0], "major_radius": 10, "minor_radius": 5});
    let v = draw(&r, &mut s, "sketch.add_ellipse", args.clone());
    // centre (2) + end of the major axis (2) + minor radius (1)
    assert_eq!(dof(&v), 5);
    let mut a = args.clone();
    a["weld"] = json!(true);
    let v = draw(&r, &mut s, "sketch.add_ellipse", a);
    assert_eq!(dof(&v), 3, "{v}");
    // an ellipse whose major axis end is at the origin keeps that end free: only the centre is welded
    let v = draw(
        &r,
        &mut s,
        "sketch.add_ellipse",
        json!({"center": [10, 0], "major_radius": 10, "minor_radius": 5, "rotation_deg": 180,
               "weld": true}),
    );
    assert_eq!(dof(&v), 5, "{v}");
    let v = draw(
        &r,
        &mut s,
        "sketch.add_elliptic_arc",
        json!({"center": [0, 0], "major_radius": 10, "minor_radius": 5, "start_deg": 0,
               "end_deg": 90, "weld": true}),
    );
    // the ellipse's 5, two ends on the curve (4 coordinates - 2 equations = 2), - 2 for the centre
    assert_eq!(dof(&v), 5, "{v}");
}
