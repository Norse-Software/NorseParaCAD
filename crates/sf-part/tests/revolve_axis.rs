#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a revolve turns about: a line of the sketch, a straight edge of the part, a world axis
//! or (as before) the sketch's own axes. Volumes are worked out here with Pappus's theorem
//! (area of the profile times the path of its centroid) and not taken from the crate.

mod common;

use std::f64::consts::PI;

use common::{feature, only_body, part, rect, sketch_feature};
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    (r, Session::new())
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn refused<'a>(v: &'a Value, code: &str) -> &'a str {
    assert_eq!(v["ok"], json!(false), "{v}");
    assert_eq!(v["error"]["code"], json!(code), "{v}");
    v["error"]["message"].as_str().unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

fn start() -> (CommandRegistry, Session) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    (r, s)
}

fn sketch_on(r: &CommandRegistry, s: &mut Session, args: Value) -> i64 {
    ok(&run(r, s, "sketch.new", args))["sketch"]
        .as_i64()
        .unwrap()
}

fn polygon(r: &CommandRegistry, s: &mut Session, sk: i64, points: &[[f64; 2]]) {
    ok(&run(
        r,
        s,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": points, "closed": true}),
    ));
}

/// A line; the id of the entity.
fn line(
    r: &CommandRegistry,
    s: &mut Session,
    sk: i64,
    from: [f64; 2],
    to: [f64; 2],
    construction: bool,
) -> i64 {
    ok(&run(
        r,
        s,
        "sketch.add_line",
        json!({"sketch": sk, "from": from, "to": to, "construction": construction}),
    ))["entities"][0]
        .as_i64()
        .unwrap()
}

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    let b = bodies(r, s);
    assert_eq!(b.len(), 1, "{b:?}");
    b[0]["volume"].as_f64().unwrap()
}

fn revolve(r: &CommandRegistry, s: &mut Session, fields: Value) -> Value {
    run(r, s, "feature.add_revolve", fields)
}

// ------------------------------------------------------------ a slanted line

/// A rectangle beside a line from the origin at 45 degrees: from 10 to 40 along the line and
/// from 10 to 15 away from it. Area 30 * 5 = 150, its centroid 12.5 from the line.
const SLANT_AREA: f64 = 150.0;
const SLANT_CENTROID: f64 = 12.5;

fn slanted(r: &CommandRegistry, s: &mut Session, construction: bool) -> (i64, i64) {
    let sk = sketch_on(r, s, json!({"plane": "XY"}));
    let c = std::f64::consts::FRAC_1_SQRT_2;
    let at = |along: f64, away: f64| [c * along - c * away, c * along + c * away];
    polygon(
        r,
        s,
        sk,
        &[
            at(10.0, 10.0),
            at(40.0, 10.0),
            at(40.0, 15.0),
            at(10.0, 15.0),
        ],
    );
    let axis = line(r, s, sk, [0.0, 0.0], [50.0 * c, 50.0 * c], construction);
    (sk, axis)
}

#[test]
fn a_slanted_construction_line_turns_the_profile_by_pappus() {
    let (r, mut s) = start();
    let (sk, axis) = slanted(&r, &mut s, true);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": axis}),
    ));
    let full = SLANT_AREA * 2.0 * PI * SLANT_CENTROID;
    assert!(close(volume(&r, &mut s), full), "{}", volume(&r, &mut s));
}

#[test]
fn an_ordinary_line_of_the_sketch_can_be_the_axis_too() {
    let (r, mut s) = start();
    let (sk, axis) = slanted(&r, &mut s, false);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": axis}),
    ));
    assert!(close(
        volume(&r, &mut s),
        SLANT_AREA * 2.0 * PI * SLANT_CENTROID
    ));
}

#[test]
fn part_of_a_turn_is_that_part_of_the_volume() {
    for (angle, share) in [(90.0, 0.25), (180.0, 0.5), (45.0, 0.125)] {
        let (r, mut s) = start();
        let (sk, axis) = slanted(&r, &mut s, true);
        ok(&revolve(
            &r,
            &mut s,
            json!({"sketch_id": sk, "axis_line": axis, "angle": angle.to_string()}),
        ));
        let want = SLANT_AREA * 2.0 * PI * SLANT_CENTROID * share;
        assert!(
            close(volume(&r, &mut s), want),
            "{angle}: {}",
            volume(&r, &mut s)
        );
    }
}

fn z_extent(r: &CommandRegistry, s: &mut Session) -> (f64, f64) {
    let b = &bodies(r, s)[0]["bbox"];
    (b["min"][2].as_f64().unwrap(), b["max"][2].as_f64().unwrap())
}

#[test]
fn the_turn_goes_the_right_hand_way_about_the_line_and_reversed_goes_the_other() {
    // the profile is on the left of the line (towards +v where v = z cross u... here
    // u = (1, 1, 0) / sqrt 2 and v = (-1, 1, 0) / sqrt 2, and u x v = +z): a quarter turn
    // carries the far edge, 15 from the axis, up to z = 15 and no lower than the sketch plane
    let (r, mut s) = start();
    let (sk, axis) = slanted(&r, &mut s, true);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": axis, "angle": "90"}),
    ));
    let (lo, hi) = z_extent(&r, &mut s);
    assert!(lo.abs() < 1e-4 && (hi - 15.0).abs() < 1e-4, "{lo} {hi}");

    let (r, mut s) = start();
    let (sk, axis) = slanted(&r, &mut s, true);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": axis, "angle": "90", "reversed": true}),
    ));
    let (lo, hi) = z_extent(&r, &mut s);
    assert!(hi.abs() < 1e-4 && (lo + 15.0).abs() < 1e-4, "{lo} {hi}");
    assert!(close(
        volume(&r, &mut s),
        SLANT_AREA * 2.0 * PI * SLANT_CENTROID / 4.0
    ));
}

#[test]
fn both_shares_the_angle_half_each_way_about_the_line() {
    let (r, mut s) = start();
    let (sk, axis) = slanted(&r, &mut s, true);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": axis, "angle": "90", "both": true}),
    ));
    // 45 degrees either side of the sketch plane: the farthest point, 15 away, reaches
    // 15 * sin 45 above and below
    let reach = 15.0 * 45.0_f64.to_radians().sin();
    let (lo, hi) = z_extent(&r, &mut s);
    assert!(
        (hi - reach).abs() < 1e-4 && (lo + reach).abs() < 1e-4,
        "{lo} {hi}"
    );
    assert!(close(
        volume(&r, &mut s),
        SLANT_AREA * 2.0 * PI * SLANT_CENTROID / 4.0
    ));
}

#[test]
fn with_no_axis_given_the_one_construction_line_is_used_and_it_is_said() {
    let (r, mut s) = start();
    let (sk, _) = slanted(&r, &mut s, true);
    let made = revolve(&r, &mut s, json!({"sketch_id": sk}));
    ok(&made);
    assert!(close(
        volume(&r, &mut s),
        SLANT_AREA * 2.0 * PI * SLANT_CENTROID
    ));
    let said = made["warnings"].to_string();
    assert!(said.contains("construction line"), "{said}");
    // the file does not carry an axis it was not given
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": 2}))).clone();
    assert!(f["feature"].get("axis").is_none(), "{f}");
}

#[test]
fn with_no_axis_and_no_construction_line_it_is_the_sketch_x_axis() {
    let (r, mut s) = start();
    let sk = sketch_on(&r, &mut s, json!({"plane": "XY"}));
    polygon(
        &r,
        &mut s,
        sk,
        &[[0.0, 5.0], [30.0, 5.0], [30.0, 10.0], [0.0, 10.0]],
    );
    ok(&revolve(&r, &mut s, json!({"sketch_id": sk})));
    assert!(close(volume(&r, &mut s), PI * (100.0 - 25.0) * 30.0));
}

#[test]
fn a_construction_line_that_is_not_in_the_way_is_ignored_when_an_axis_is_named() {
    // a centre line is drawn, but the sketch's own Y axis was asked for: the rectangle at
    // x 5..15 turned about Y is a ring of radii 5 and 15 and height 10
    let (r, mut s) = start();
    let sk = sketch_on(&r, &mut s, json!({"plane": "XY"}));
    polygon(
        &r,
        &mut s,
        sk,
        &[[5.0, 0.0], [15.0, 0.0], [15.0, 10.0], [5.0, 10.0]],
    );
    line(&r, &mut s, sk, [30.0, 0.0], [30.0, 10.0], true);
    ok(&revolve(&r, &mut s, json!({"sketch_id": sk, "axis": "Y"})));
    assert!(close(volume(&r, &mut s), PI * (225.0 - 25.0) * 10.0));
}

#[test]
fn two_construction_lines_and_no_axis_is_a_question_not_a_guess() {
    let (r, mut s) = start();
    let sk = sketch_on(&r, &mut s, json!({"plane": "XY"}));
    polygon(
        &r,
        &mut s,
        sk,
        &[[5.0, 0.0], [15.0, 0.0], [15.0, 10.0], [5.0, 10.0]],
    );
    let a = line(&r, &mut s, sk, [0.0, -5.0], [0.0, 20.0], true);
    let b = line(&r, &mut s, sk, [-5.0, 30.0], [30.0, 30.0], true);
    let made = revolve(&r, &mut s, json!({"sketch_id": sk}));
    let said = made["warnings"].to_string();
    assert!(
        said.contains("2 construction lines") && said.contains("axis_line"),
        "{said}"
    );
    assert!(
        said.contains(&a.to_string()) && said.contains(&b.to_string()),
        "{said}"
    );
    // naming one fixes it
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"axis_line": a}}),
    ));
    assert!(close(volume(&r, &mut s), PI * (225.0 - 25.0) * 10.0));
}

// ------------------------------------------------------------- world axes

fn ring_about(
    plane: &str,
    axis: &str,
    lo: [f64; 2],
    hi: [f64; 2],
) -> (CommandRegistry, Session, Value) {
    let (r, mut s) = start();
    let sk = sketch_on(&r, &mut s, json!({"plane": plane}));
    polygon(&r, &mut s, sk, &[lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]);
    let made = revolve(&r, &mut s, json!({"sketch_id": sk, "axis": axis}));
    (r, s, made)
}

#[test]
fn the_world_x_axis_turns_a_profile_above_it_by_pappus() {
    // x 5..15, y 2..6 on the XY plane: area 40, centroid 4 from the world X axis
    let (r, mut s, made) = ring_about("XY", "world_x", [5.0, 2.0], [15.0, 6.0]);
    ok(&made);
    assert!(close(volume(&r, &mut s), 40.0 * 2.0 * PI * 4.0));
}

#[test]
fn the_world_y_axis_turns_a_profile_beside_it_by_pappus() {
    // the same rectangle: its centroid is 10 from the world Y axis
    let (r, mut s, made) = ring_about("XY", "world_y", [5.0, 2.0], [15.0, 6.0]);
    ok(&made);
    assert!(close(volume(&r, &mut s), 40.0 * 2.0 * PI * 10.0));
}

#[test]
fn the_world_z_axis_turns_a_profile_on_the_xz_plane() {
    // x 5..15 and z 0..10 (the XZ plane's second direction is up): area 100, centroid 10
    let (r, mut s, made) = ring_about("XZ", "world_z", [5.0, 0.0], [15.0, 10.0]);
    ok(&made);
    assert!(close(volume(&r, &mut s), 100.0 * 2.0 * PI * 10.0));
}

#[test]
fn a_world_axis_at_right_angles_to_the_sketch_plane_is_refused() {
    let (_, _, made) = ring_about("XY", "world_z", [5.0, 2.0], [15.0, 6.0]);
    let said = made["warnings"].to_string();
    assert!(
        said.contains("runs across the plane of the sketch"),
        "{said}"
    );
}

#[test]
fn a_world_axis_through_the_profile_is_refused_with_the_depth_on_each_side() {
    // y from -4 to 6 about the world X axis: 4 on one side, 6 on the other
    let (_, _, made) = ring_about("XY", "world_x", [5.0, -4.0], [15.0, 6.0]);
    let said = made["warnings"].to_string();
    assert!(said.contains("both sides of the axis"), "{said}");
    assert!(said.contains("4.000") && said.contains("6.000"), "{said}");
}

// ------------------------------------------------- a profile across the axis

#[test]
fn a_profile_across_the_sketch_axis_is_a_clear_error_and_leaves_no_body() {
    // today (before the check) the kernel refused it too, with a message that did not say why
    let f = vec![
        sketch_feature(1, "XY", json!([rect([5.0, -5.0], [15.0, 5.0])])),
        feature(
            "revolve",
            2,
            json!({"sketch_id": 1, "axis": "X", "angle": "360"}),
        ),
    ];
    sf_kernel::init();
    let built = sf_part::rebuild(&part(f), "");
    assert_eq!(built.errors.len(), 1, "{:?}", built.errors);
    assert!(
        built.errors[0].1.contains("both sides of the axis"),
        "{}",
        built.errors[0].1
    );
    assert!(built.bodies.iter().all(|b| !b.valid()));
}

#[test]
fn a_profile_with_an_edge_on_the_axis_is_fine() {
    // the rectangle's lower side lies on the X axis: a solid cylinder of radius 10, length 30
    let f = vec![
        sketch_feature(1, "XY", json!([rect([0.0, 0.0], [30.0, 10.0])])),
        feature("revolve", 2, json!({"sketch_id": 1, "axis": "X"})),
    ];
    sf_kernel::init();
    let p = only_body(&sf_part::rebuild(&part(f), ""));
    assert!(close(p.volume, PI * 100.0 * 30.0), "{}", p.volume);
}

#[test]
fn a_profile_across_a_slanted_line_is_refused_too() {
    let (r, mut s) = start();
    let sk = sketch_on(&r, &mut s, json!({"plane": "XY"}));
    // a square 10 by 10 whose diagonal is the line y = x
    polygon(
        &r,
        &mut s,
        sk,
        &[[10.0, 0.0], [20.0, 10.0], [10.0, 20.0], [0.0, 10.0]],
    );
    let axis = line(&r, &mut s, sk, [0.0, 0.0], [30.0, 30.0], true);
    let made = revolve(&r, &mut s, json!({"sketch_id": sk, "axis_line": axis}));
    assert!(
        made["warnings"]
            .to_string()
            .contains("both sides of the axis"),
        "{made}"
    );
}

// -------------------------------------------------------- a straight part edge

/// A box 20 x 30 x 10 with a sketch on its top face (the sketch's x and y are the world's,
/// the plane is at z = 10) holding a rectangle x 5..15, y 3..8. The edge along the front of
/// the top, from (0,0,10) to (20,0,10), is edge 9: the rectangle is 3 to 8 from it, so its
/// area is 50 and its centroid 5.5 from the edge.
fn box_with_rectangle() -> (CommandRegistry, Session, i64) {
    let (r, mut s) = start();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 30, "c": 10}),
    ));
    let sk = sketch_on(&r, &mut s, json!({"face": {"near": [10.0, 15.0, 10.0]}}));
    polygon(
        &r,
        &mut s,
        sk,
        &[[5.0, 3.0], [15.0, 3.0], [15.0, 8.0], [5.0, 8.0]],
    );
    (r, s, sk)
}

const BOX: f64 = 20.0 * 30.0 * 10.0;
const EDGE_RING: f64 = 50.0 * 2.0 * PI * 5.5;
const FRONT_TOP_EDGE: [f64; 3] = [10.0, 0.0, 10.0];

#[test]
fn a_straight_edge_of_the_part_is_the_axis() {
    // a quarter turn up from the top face stands clear of the box: it only adds volume
    let (r, mut s, sk) = box_with_rectangle();
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_edge": {"near": FRONT_TOP_EDGE}, "angle": "90"}),
    ));
    assert!(
        close(volume(&r, &mut s), BOX + EDGE_RING / 4.0),
        "{}",
        volume(&r, &mut s)
    );
}

#[test]
fn reversed_about_an_edge_turns_into_the_part() {
    // the other way the quarter ring (radii 3 to 8, x 5..15) is inside the box: a join adds
    // nothing, a cut takes exactly the quarter ring out
    let (r, mut s, sk) = box_with_rectangle();
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_edge": {"near": FRONT_TOP_EDGE}, "angle": "90", "reversed": true}),
    ));
    assert!(close(volume(&r, &mut s), BOX));

    let (r, mut s, sk) = box_with_rectangle();
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_edge": {"near": FRONT_TOP_EDGE}, "angle": "90",
               "reversed": true, "operation": "cut"}),
    ));
    assert!(
        close(volume(&r, &mut s), BOX - EDGE_RING / 4.0),
        "{}",
        volume(&r, &mut s)
    );
}

#[test]
fn a_full_turn_about_an_edge_as_its_own_body_is_the_ring() {
    let (r, mut s, sk) = box_with_rectangle();
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_edge": {"near": FRONT_TOP_EDGE}, "operation": "new"}),
    ));
    let b = bodies(&r, &mut s);
    assert_eq!(b.len(), 2, "{b:?}");
    let ring = b
        .iter()
        .find(|x| x["volume"].as_f64().unwrap() < BOX - 1.0)
        .unwrap();
    assert!(close(ring["volume"].as_f64().unwrap(), EDGE_RING), "{ring}");
}

#[test]
fn the_axis_edge_follows_the_part_when_it_changes() {
    // the box grows to 14 high: the sketch rides on the face, the axis on the edge, and the
    // quarter turn up from the top is still the same ring on top of the taller box
    let (r, mut s, sk) = box_with_rectangle();
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_edge": {"near": FRONT_TOP_EDGE}, "angle": "90"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"c": 14}}),
    ));
    let want = 20.0 * 30.0 * 14.0 + EDGE_RING / 4.0;
    assert!(close(volume(&r, &mut s), want), "{}", volume(&r, &mut s));
    // and what the feature remembers of the edge moves with it: it was at z = 10, it is at 14
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": 3}))).clone();
    assert!(
        close(
            f["feature"]["axis_ref"]["centre"][2].as_f64().unwrap(),
            14.0
        ),
        "{f}"
    );
}

#[test]
fn an_edge_that_is_not_straight_cannot_be_the_axis() {
    let (r, mut s) = start();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 20}),
    ));
    let sk = sketch_on(&r, &mut s, json!({"plane": "XY"}));
    polygon(
        &r,
        &mut s,
        sk,
        &[[30.0, 0.0], [40.0, 0.0], [40.0, 5.0], [30.0, 5.0]],
    );
    let circles = ok(&run(
        &r,
        &mut s,
        "model.edges",
        json!({"where": {"type": "circle"}}),
    ))["edges"]
        .clone();
    let at = circles[0]["centre"].clone();
    let made = revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_edge": {"near": at}}),
    );
    let said = refused(&made, "invalid_input");
    assert!(said.contains("not straight"), "{said}");
}

#[test]
fn an_edge_description_that_fits_several_edges_is_refused() {
    let (r, mut s, sk) = box_with_rectangle();
    let made = revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_edge": {"where": {"type": "line", "direction": "x"}}}),
    );
    let said = refused(&made, "ambiguous_pick");
    assert!(said.contains("4 edges; one is needed"), "{said}");
}

// ------------------------------------------------------ axis_line mistakes

fn warned(made: &Value) -> String {
    ok(made);
    made["warnings"].to_string()
}

#[test]
fn an_axis_line_that_is_not_in_the_sketch_is_said() {
    let (r, mut s) = start();
    let (sk, _) = slanted(&r, &mut s, true);
    let said = warned(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": 9999}),
    ));
    assert!(
        said.contains("the sketch has no line 9999 to turn about"),
        "{said}"
    );
}

#[test]
fn an_arc_or_a_circle_is_not_an_axis() {
    let (r, mut s) = start();
    let (sk, _) = slanted(&r, &mut s, true);
    let c = ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [-30.0, 0.0], "radius": 3.0, "construction": true}),
    ))["entities"][0]
        .as_i64()
        .unwrap();
    let said = warned(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": c}),
    ));
    assert!(
        said.contains(&format!(
            "entity {c} of the sketch is a circle, not a straight line"
        )),
        "{said}"
    );
}

#[test]
fn a_line_with_no_length_is_not_an_axis() {
    let mut f = vec![
        sketch_feature(
            1,
            "XY",
            json!([rect([5.0, 0.0], [15.0, 10.0]),
                   {"op": "line", "p1": [0.0, 0.0], "p2": [0.0, 0.0], "construction": true}]),
        ),
        feature("revolve", 2, json!({"sketch_id": 1})),
    ];
    // the id of the degenerate line, from the sketch as drawn
    let id = f[0]["sketch"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["construction"] == json!(true))
        .map(|e| e["id"].clone())
        .expect("the construction line");
    f[1]["axis_line"] = id.clone();
    sf_kernel::init();
    let built = sf_part::rebuild(&part(f), "");
    assert_eq!(built.errors.len(), 1, "{:?}", built.errors);
    assert!(
        built.errors[0]
            .1
            .contains(&format!("line {id} of the sketch has no length")),
        "{}",
        built.errors[0].1
    );
}

#[test]
fn two_ways_of_naming_the_axis_are_refused() {
    let (r, mut s) = start();
    let (sk, axis) = slanted(&r, &mut s, true);
    for fields in [
        json!({"sketch_id": sk, "axis": "world_x", "axis_line": axis}),
        json!({"sketch_id": sk, "axis": "Y", "axis_line": axis}),
        json!({"sketch_id": sk, "axis_line": axis, "axis_edge": {"index": 0}}),
        json!({"sketch_id": sk, "axis": "X", "axis_edge": {"index": 0}}),
    ] {
        let said = refused(&revolve(&r, &mut s, fields.clone()), "invalid_input").to_owned();
        assert!(
            said.contains("Give one way to name the axis"),
            "{fields}: {said}"
        );
    }
    // nothing was added
    assert_eq!(
        ok(&run(&r, &mut s, "part.rebuild", json!({})))["bodies"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn a_file_with_two_ways_in_it_does_not_build() {
    let f = vec![
        sketch_feature(1, "XY", json!([rect([5.0, 0.0], [15.0, 10.0])])),
        feature(
            "revolve",
            2,
            json!({"sketch_id": 1, "axis": "Y", "axis_line": 3}),
        ),
    ];
    sf_kernel::init();
    let built = sf_part::rebuild(&part(f), "");
    assert!(
        built.errors[0].1.contains("named in more than one way"),
        "{:?}",
        built.errors
    );
}

// ------------------------------------------------------------- old files

fn legacy(axis: &str, extra: Value) -> Vec<Value> {
    let mut rev = json!({"id": 2, "name": "Revolve", "type": "revolve", "suppressed": false,
        "sketch_id": 1, "profiles": [], "angle": "360", "operation": "new", "body_name": "",
        "axis": axis, "axis_entity": 0, "reversed": false});
    rev.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    vec![
        sketch_feature(1, "XY", json!([rect([5.0, 5.0], [15.0, 12.0])])),
        rev,
    ]
}

#[test]
fn a_stored_revolve_about_x_or_y_builds_as_it_always_did() {
    sf_kernel::init();
    // x 5..15, y 5..12: area 70; about X the centroid is 8.5 away, about Y it is 10
    let x = only_body(&sf_part::rebuild(&part(legacy("X", json!({}))), ""));
    assert!(close(x.volume, 70.0 * 2.0 * PI * 8.5), "{}", x.volume);
    let y = only_body(&sf_part::rebuild(&part(legacy("Y", json!({}))), ""));
    assert!(close(y.volume, 70.0 * 2.0 * PI * 10.0), "{}", y.volume);
}

#[test]
fn a_stored_axis_x_is_not_changed_by_a_construction_line_in_its_sketch() {
    // an old file said X in so many words: it still means X
    sf_kernel::init();
    let mut f = legacy("X", json!({}));
    let c = json!({"op": "line", "p1": [0.0, 30.0], "p2": [30.0, 30.0], "construction": true});
    f[0] = sketch_feature(1, "XY", json!([rect([5.0, 5.0], [15.0, 12.0]), c]));
    let p = only_body(&sf_part::rebuild(&part(f), ""));
    assert!(close(p.volume, 70.0 * 2.0 * PI * 8.5), "{}", p.volume);
}

#[test]
fn a_stored_entity_axis_still_works_and_a_lost_one_falls_back_to_x_with_a_note() {
    sf_kernel::init();
    let sketch = |ops: Value| sketch_feature(1, "XY", ops);
    // the vertical line x = 0 as the axis: x 5..15, y 5..12 gives a centroid 10 away
    let ops = json!([rect([5.0, 5.0], [15.0, 12.0]),
                     {"op": "line", "p1": [0.0, 0.0], "p2": [0.0, 20.0]}]);
    let s = sketch(ops.clone());
    let id = s["sketch"]["entities"].as_array().unwrap().last().unwrap()["id"].clone();
    let mut f = legacy("entity", json!({"axis_entity": id}));
    f[0] = s;
    let p = only_body(&sf_part::rebuild(&part(f), ""));
    assert!(close(p.volume, 70.0 * 2.0 * PI * 10.0), "{}", p.volume);

    let mut f = legacy("entity", json!({"axis_entity": 9999}));
    f[0] = sketch(ops);
    let built = sf_part::rebuild(&part(f), "");
    let p = only_body(&built);
    assert!(close(p.volume, 70.0 * 2.0 * PI * 8.5), "{}", p.volume);
    assert!(
        built
            .log
            .iter()
            .any(|l| l.contains("turned about the sketch X axis instead")),
        "{:?}",
        built.log
    );
}

#[test]
fn a_stored_axis_x_next_to_an_axis_line_means_the_line() {
    // an older file wrote `axis` "X" for every revolve: next to a line it is not a second way
    sf_kernel::init();
    let mut f = legacy("X", json!({}));
    let ops = json!([rect([5.0, 5.0], [15.0, 12.0]),
                     {"op": "line", "p1": [0.0, 0.0], "p2": [0.0, 20.0], "construction": true}]);
    f[0] = sketch_feature(1, "XY", ops);
    let id = f[0]["sketch"]["entities"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["id"]
        .clone();
    f[1]["axis_line"] = id;
    // the vertical line is the axis: the centroid, at x = 10, is 10 from it
    let p = only_body(&sf_part::rebuild(&part(f), ""));
    assert!(close(p.volume, 70.0 * 2.0 * PI * 10.0), "{}", p.volume);
}

#[test]
fn a_kept_reference_to_a_curved_edge_does_not_build() {
    // take the reference of a round edge from a fillet, then use it as an axis
    let (r, mut s) = start();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 20}),
    ));
    let sk = sketch_on(&r, &mut s, json!({"plane": "XY"}));
    polygon(
        &r,
        &mut s,
        sk,
        &[[30.0, 0.0], [40.0, 0.0], [40.0, 5.0], [30.0, 5.0]],
    );
    let circles = ok(&run(
        &r,
        &mut s,
        "model.edges",
        json!({"where": {"type": "circle"}}),
    ))["edges"]
        .clone();
    let at = circles[0]["centre"].clone();
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": at}], "radius": 1}),
    ));
    let fillet = ok(&run(&r, &mut s, "feature.get", json!({"feature": 3}))).clone();
    let reference = fillet["feature"]["refs"][0].clone();
    ok(&run(&r, &mut s, "feature.remove", json!({"feature": 3})));
    let rev = json!({"id": 9, "name": "Turn", "type": "revolve", "suppressed": false,
        "sketch_id": sk, "profiles": [], "angle": "360", "operation": "new", "body_name": "",
        "reversed": false, "explicit_direction": true, "axis_ref": reference});
    s.document_mut(None)
        .unwrap()
        .model
        .get_mut("features")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(rev);
    let v = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert!(
        v.to_string().contains("the axis edge is not straight"),
        "{v}"
    );
}

// ------------------------------------------- undo, files and editing

fn measure(r: &CommandRegistry, s: &mut Session, doc: Option<&str>) -> f64 {
    let args = doc.map_or(json!({}), |d| json!({"doc": d}));
    let v = ok(&run(r, s, "part.measure", args)).clone();
    v["bodies"][0]["volume"].as_f64().unwrap()
}

#[test]
fn undo_and_redo_bring_the_axis_with_them() {
    let (r, mut s) = start();
    let (sk, axis) = slanted(&r, &mut s, true);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": axis, "angle": "180"}),
    ));
    let want = SLANT_AREA * 2.0 * PI * SLANT_CENTROID / 2.0;
    assert!(close(volume(&r, &mut s), want));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(bodies(&r, &mut s).len(), 0);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(close(volume(&r, &mut s), want));
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": 2}))).clone();
    assert_eq!(f["feature"]["axis_line"], json!(axis));
}

fn scratch(label: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sf-revolve-axis-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_line_axis_and_an_edge_axis_survive_save_and_open() {
    let d = scratch("save");
    // a line
    let (r, mut s) = start();
    s.project_dir = Some(d.clone());
    let (sk, axis) = slanted(&r, &mut s, true);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": axis, "angle": "90"}),
    ));
    ok(&run(&r, &mut s, "document.save", json!({"path": "line"})));
    let opened = run(&r, &mut s, "document.open", json!({"path": "line.sforge"}));
    let doc = ok(&opened)["doc"].as_str().unwrap().to_owned();
    assert!(close(
        measure(&r, &mut s, Some(&doc)),
        SLANT_AREA * 2.0 * PI * SLANT_CENTROID / 4.0
    ));
    let f = ok(&run(
        &r,
        &mut s,
        "feature.get",
        json!({"doc": doc, "feature": 2}),
    ))
    .clone();
    assert_eq!(f["feature"]["axis_line"], json!(axis));

    // an edge
    let (r, mut s, sk) = box_with_rectangle();
    s.project_dir = Some(d);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_edge": {"near": FRONT_TOP_EDGE}, "angle": "90"}),
    ));
    ok(&run(&r, &mut s, "document.save", json!({"path": "edge"})));
    let opened = run(&r, &mut s, "document.open", json!({"path": "edge.sforge"}));
    let doc = ok(&opened)["doc"].as_str().unwrap().to_owned();
    assert!(close(
        measure(&r, &mut s, Some(&doc)),
        BOX + EDGE_RING / 4.0
    ));
    let f = ok(&run(
        &r,
        &mut s,
        "feature.get",
        json!({"doc": doc, "feature": 3}),
    ))
    .clone();
    assert!(f["feature"]["axis_ref"].is_object(), "{f}");
    assert!(f["feature"].get("axis_edge").is_none(), "{f}");
}

#[test]
fn updating_the_axis_replaces_the_old_way_of_naming_it() {
    let (r, mut s) = start();
    let sk = sketch_on(&r, &mut s, json!({"plane": "XY"}));
    // x 5..15, y 2..6 (feature 1 is the sketch)
    polygon(
        &r,
        &mut s,
        sk,
        &[[5.0, 2.0], [15.0, 2.0], [15.0, 6.0], [5.0, 6.0]],
    );
    let tilted = line(&r, &mut s, sk, [-10.0, -10.0], [20.0, 20.0], true);
    // a stored feature of the old kind: axis X written out
    let legacy_feature = json!({"id": 2, "name": "Revolve", "type": "revolve", "suppressed": false,
        "sketch_id": sk, "profiles": [], "angle": "360", "operation": "new", "body_name": "",
        "axis": "X", "axis_entity": 0, "reversed": false});
    s.document_mut(None)
        .unwrap()
        .model
        .get_mut("features")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(legacy_feature);
    let about_x = 40.0 * 2.0 * PI * 4.0;
    assert!(close(volume(&r, &mut s), about_x));

    // a line: the stored `axis` goes, so the two do not disagree
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"axis_line": tilted}}),
    ));
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": 2}))).clone();
    assert!(
        f["feature"].get("axis").is_none() && f["feature"]["axis_line"] == json!(tilted),
        "{f}"
    );
    // a named axis takes the line away
    let again = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"axis": "world_y"}}),
    );
    ok(&again);
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": 2}))).clone();
    assert!(
        f["feature"].get("axis_line").is_none() && f["feature"]["axis"] == json!("world_y"),
        "{f}"
    );
    assert!(close(volume(&r, &mut s), 40.0 * 2.0 * PI * 10.0));

    // null takes the axis away: the file says nothing again
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"axis": null}}),
    ));
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": 2}))).clone();
    assert!(f["feature"].get("axis").is_none(), "{f}");
}

#[test]
fn an_update_naming_two_ways_is_refused_and_changes_nothing() {
    let (r, mut s) = start();
    let (sk, axis) = slanted(&r, &mut s, true);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": axis}),
    ));
    let said = refused(
        &run(
            &r,
            &mut s,
            "feature.update",
            json!({"feature": 2, "set": {"axis": "world_x", "axis_line": axis}}),
        ),
        "invalid_input",
    )
    .to_owned();
    assert!(said.contains("Give one way to name the axis"), "{said}");
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": 2}))).clone();
    assert_eq!(f["feature"]["axis_line"], json!(axis));
    assert!(f["feature"].get("axis").is_none());
}

#[test]
fn updating_to_an_edge_axis_keeps_a_reference_and_drops_the_line() {
    let (r, mut s, sk) = box_with_rectangle();
    let tilt = line(&r, &mut s, sk, [-5.0, -5.0], [-1.0, -1.0], true);
    ok(&revolve(
        &r,
        &mut s,
        json!({"sketch_id": sk, "axis_line": tilt, "angle": "90", "operation": "new"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 3, "set": {"axis_edge": {"near": FRONT_TOP_EDGE}, "operation": "join"}}),
    ));
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": 3}))).clone();
    assert!(
        f["feature"]["axis_ref"].is_object() && f["feature"].get("axis_line").is_none(),
        "{f}"
    );
    assert!(
        close(volume(&r, &mut s), BOX + EDGE_RING / 4.0),
        "{}",
        volume(&r, &mut s)
    );
}

#[test]
fn the_fields_a_dialog_needs_are_in_the_schema() {
    let (r, mut s) = start();
    let list = ok(&run(&r, &mut s, "commands.list", json!({}))).to_string();
    for word in ["axis_line", "axis_edge", "world_x", "world_y", "world_z"] {
        assert!(list.contains(word), "{word} is not in commands.list");
    }
}
