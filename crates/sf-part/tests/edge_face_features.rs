#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Chamfers with unequal sides, a fillet with a changing radius, draft, split and thicken, made
//! through the commands. Volumes are worked out here from the formulas of the shapes: the
//! triangle prism a chamfer takes away, the integral of the section a round takes along its
//! edge, the section of a drafted box, slabs and halves.

mod common;

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const A: f64 = 40.0;
const B: f64 = 30.0;
const H: f64 = 20.0;
const BOX: f64 = A * B * H;

fn near(a: f64, b: f64) -> bool {
    common::near(a, b)
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * a.abs().max(b.abs()).max(1.0)
}

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    r.call(&mut s, "part.new", json!({}));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

/// 40 x 30 x 20, its height the parameter `h`.
fn block(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "param.set",
        json!({"name": "h", "expression": "20"}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": "h"}),
    ));
}

fn set_h(r: &CommandRegistry, s: &mut Session, h: f64) {
    ok(&run(
        r,
        s,
        "param.set",
        json!({"name": "h", "expression": h.to_string()}),
    ));
}

fn measure(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.measure", json!({}))).clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    measure(r, s)["total_volume"].as_f64().unwrap()
}

fn body_count(r: &CommandRegistry, s: &mut Session) -> usize {
    measure(r, s)["bodies"].as_array().unwrap().len()
}

fn errors(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"].clone()
}

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    errors(r, s)[0]["message"].as_str().unwrap().to_owned()
}

/// Added area of the faces the filter picks.
fn area_of(r: &CommandRegistry, s: &mut Session, filter: Value) -> f64 {
    ok(&run(r, s, "model.faces", json!({"where": filter})))["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["area"].as_f64().unwrap())
        .sum()
}

fn top_area(r: &CommandRegistry, s: &mut Session) -> f64 {
    area_of(r, s, json!({"facing": "top"}))
}

/// The edge along x at the front and the top: y = 0, z = h.
fn top_front(h: f64) -> Value {
    json!({"near": [20, 0, h]})
}

fn sides() -> Value {
    json!([
        {"where": {"facing": "left"}},
        {"where": {"facing": "right"}},
        {"where": {"facing": "front"}},
        {"where": {"facing": "back"}}
    ])
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-edgeface-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Save the part, open it again in a new session and hand that back.
fn round_trip(r: &CommandRegistry, s: &mut Session, name: &str) -> Session {
    let dir = temp_dir(name);
    s.project_dir = Some(dir.clone());
    ok(&run(r, s, "document.save", json!({"path": name})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        r,
        &mut t,
        "document.open",
        json!({"path": format!("{name}.sforge")}),
    ));
    t
}

// ------------------------------------------------------------------ chamfer

#[test]
fn two_distances_cut_a_triangle_prism_with_the_first_distance_on_the_upper_face() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [top_front(20.0)], "mode": "two_distances", "distance": 5, "distance2": 3}),
    );
    assert_eq!(ok(&v)["references"], 1, "{v}");
    assert!(near(volume(&r, &mut s), BOX - 0.5 * 5.0 * 3.0 * A));
    assert!(near(top_area(&r, &mut s), A * (B - 5.0)));
    // the front face lost the other leg
    assert!(near(
        area_of(&r, &mut s, json!({"facing": "front"})),
        A * (H - 3.0)
    ));
}

#[test]
fn flip_measures_the_first_distance_on_the_other_face() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [top_front(20.0)], "mode": "two_distances", "distance": 5, "distance2": 3, "flip": true}),
    ))["feature"]
        .clone();
    assert!(near(top_area(&r, &mut s), A * (B - 3.0)));
    assert!(near(volume(&r, &mut s), BOX - 7.5 * A));
    // and back again through an update
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"flip": false}}),
    ));
    assert!(near(top_area(&r, &mut s), A * (B - 5.0)));
}

#[test]
fn distance_and_angle_cut_the_other_leg_by_the_tangent() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [top_front(20.0)], "mode": "distance_angle", "distance": 6, "angle": 30}),
    ));
    let leg = 6.0 * 30.0_f64.to_radians().tan();
    assert!(close(volume(&r, &mut s), BOX - 0.5 * 6.0 * leg * A, 1e-6));
    assert!(near(top_area(&r, &mut s), A * (B - 6.0)));
}

#[test]
fn a_chamfer_with_missing_or_stray_sides_is_refused() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let edge = json!([top_front(20.0)]);
    let v = run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": edge, "mode": "two_distances", "distance": 2}),
    );
    assert_eq!(code(&v), "invalid_input");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("distance2")
    );
    let v = run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": edge, "mode": "distance_angle", "distance": 2}),
    );
    assert!(v["error"]["message"].as_str().unwrap().contains("angle"));
    let v = run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": edge, "distance": 2, "distance2": 1}),
    );
    assert_eq!(code(&v), "invalid_input");
    let v = run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": edge, "mode": "sloped", "distance": 2}),
    );
    assert_eq!(code(&v), "invalid_input");
    // nothing was added
    assert!(near(volume(&r, &mut s), BOX));
    // an angle that cannot be cut is a feature that says why
    let v = run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": edge, "mode": "distance_angle", "distance": 2, "angle": 120}),
    );
    assert_eq!(v["ok"], true);
    assert!(first_error(&r, &mut s).contains("between 0 and 90"));
    assert!(near(volume(&r, &mut s), BOX));
}

#[test]
fn the_same_edge_is_chamfered_when_the_part_gets_taller() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [top_front(20.0)], "mode": "two_distances", "distance": 5, "distance2": 3}),
    ));
    set_h(&r, &mut s, 35.0);
    assert_eq!(errors(&r, &mut s), json!([]));
    assert!(near(volume(&r, &mut s), A * B * 35.0 - 7.5 * A));
    // the cut is still at the top: the top face is the narrower one
    assert!(near(top_area(&r, &mut s), A * (B - 5.0)));
}

#[test]
fn chamfers_survive_saving_undo_and_the_old_mode_is_unchanged() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [top_front(20.0)], "mode": "two_distances", "distance": 5, "distance2": 3}),
    ));
    let mut t = round_trip(&r, &mut s, "chamfer");
    assert!(near(volume(&r, &mut t), BOX - 7.5 * A));
    set_h(&r, &mut t, 30.0);
    assert!(near(volume(&r, &mut t), A * B * 30.0 - 7.5 * A));
    // undo takes the feature away again
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), BOX));
    // a plain chamfer is still the equal one and keeps the file as it was
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [top_front(20.0)], "distance": 2}),
    ))["feature"]
        .clone();
    assert!(near(volume(&r, &mut s), BOX - 2.0 * A));
    let got = ok(&run(&r, &mut s, "feature.get", json!({"feature": id}))).clone();
    let f = got["feature"].as_object().unwrap();
    for key in ["mode", "distance2", "angle", "flip"] {
        assert!(!f.contains_key(key), "{key} written for a plain chamfer");
    }
}

// ------------------------------------------------------------------ fillet

/// What a round of radius growing from `r1` (at x = 0) to `r2` takes off along the whole edge.
fn variable_round(r1: f64, r2: f64) -> f64 {
    let steps = 4000;
    let ds = A / f64::from(steps);
    let mut sum = 0.0;
    for i in 0..steps {
        let x = (f64::from(i) + 0.5) * ds;
        let r = r1 + (r2 - r1) * x / A;
        sum += r * r * ds;
    }
    (1.0 - PI / 4.0) * sum
}

#[test]
fn a_variable_radius_takes_what_the_section_formula_says() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [top_front(20.0)], "radius": 3, "radius_end": 5}),
    );
    assert_eq!(ok(&v)["references"], 1, "{v}");
    let taken = BOX - volume(&r, &mut s);
    assert!(
        close(taken, variable_round(3.0, 5.0), 0.02),
        "{taken} vs {}",
        variable_round(3.0, 5.0)
    );
    // it is a round that grows, not a constant one
    assert!(taken > variable_round(3.0, 3.0) * 1.2);
    assert!(taken < variable_round(5.0, 5.0) * 0.9);
}

#[test]
fn the_radius_starts_at_the_end_with_the_smaller_coordinates() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    // 2 at x = 0 and 6 at x = 40: the thin end is at the origin side
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [top_front(20.0)], "radius": 2, "radius_end": 6}),
    ));
    let body = &measure(&r, &mut s)["bodies"][0];
    let centre = body["centre_of_mass"][0].as_f64().unwrap();
    // more is taken from the x = 40 side, so the centre of mass moves to smaller x
    assert!(centre < A / 2.0 - 0.01, "{centre}");
    let before = A / 2.0;
    // the shift equals what the first moment of the removed volume says: positions of the
    // removed material are weighted by x, with r(x)^2 as the weight
    let steps = 4000;
    let ds = A / f64::from(steps);
    let (mut moment, mut total) = (0.0, 0.0);
    for i in 0..steps {
        let x = (f64::from(i) + 0.5) * ds;
        let rr = 2.0 + 4.0 * x / A;
        moment += x * rr * rr * ds;
        total += rr * rr * ds;
    }
    let removed_centre = moment / total;
    let removed = (1.0 - PI / 4.0) * total;
    let expected = (BOX * before - removed * removed_centre) / (BOX - removed);
    assert!((centre - expected).abs() < 0.15, "{centre} vs {expected}");
}

#[test]
fn a_variable_radius_follows_the_part_and_can_be_changed() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [top_front(20.0)], "radius": 3, "radius_end": 5}),
    ))["feature"]
        .clone();
    set_h(&r, &mut s, 32.0);
    assert_eq!(errors(&r, &mut s), json!([]));
    let taken = A * B * 32.0 - volume(&r, &mut s);
    assert!(close(taken, variable_round(3.0, 5.0), 0.02), "{taken}");
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"radius_end": 3}}),
    ));
    let taken = A * B * 32.0 - volume(&r, &mut s);
    assert!(close(taken, variable_round(3.0, 3.0), 0.02), "{taken}");
    // null makes it constant again
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"radius": 4, "radius_end": null}}),
    ));
    let taken = A * B * 32.0 - volume(&r, &mut s);
    assert!(close(taken, variable_round(4.0, 4.0), 0.02), "{taken}");
}

#[test]
fn a_variable_fillet_is_saved_undone_and_refused_for_all_edges() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [top_front(20.0)], "radius": 3, "radius_end": 5}),
    ));
    let mut t = round_trip(&r, &mut s, "variable");
    let taken = BOX - volume(&r, &mut t);
    assert!(close(taken, variable_round(3.0, 5.0), 0.02), "{taken}");
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), BOX));
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"all_edges": true, "radius": 1, "radius_end": 2}),
    );
    assert_eq!(code(&v), "invalid_input");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("all_edges")
    );
    // a radius that is too big says so
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [top_front(20.0)], "radius": 1, "radius_end": 80}),
    );
    assert_eq!(v["ok"], true);
    assert!(first_error(&r, &mut s).to_lowercase().contains("fillet"));
    assert!(near(volume(&r, &mut s), BOX));
}

// ------------------------------------------------------------------ draft

/// The volume of the box with its four sides drafted by `t` (the tangent) per millimetre of
/// height, narrowing going up: the section at height z is (A - 2 z t)(B - 2 z t).
fn drafted(h: f64, t: f64) -> f64 {
    A * B * h - (A + B) * t * h * h + 4.0 / 3.0 * t * t * h * h * h
}

#[test]
fn drafting_the_four_sides_about_the_bottom_narrows_the_top() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_draft",
        json!({"faces": sides(), "angle_deg": 5}),
    );
    assert_eq!(ok(&v)["references"], 4, "{v}");
    let t = 5.0_f64.to_radians().tan();
    assert!(close(volume(&r, &mut s), drafted(H, t), 1e-6));
    assert!(close(
        top_area(&r, &mut s),
        (A - 2.0 * H * t) * (B - 2.0 * H * t),
        1e-6
    ));
    // the bottom keeps its size
    assert!(near(
        area_of(&r, &mut s, json!({"facing": "bottom"})),
        A * B
    ));
}

#[test]
fn the_neutral_plane_can_be_the_top_a_named_plane_or_a_face() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let t = 5.0_f64.to_radians().tan();
    // about the top: the top stays and the body is wider below
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_draft",
        json!({"faces": sides(), "angle_deg": 5, "neutral": "top"}),
    ))["feature"]
        .clone();
    let wider = A * B * H + (A + B) * t * H * H + 4.0 / 3.0 * t * t * H * H * H;
    assert!(close(volume(&r, &mut s), wider, 1e-6));
    assert!(near(top_area(&r, &mut s), A * B));
    // the XY plane at the bottom is the same as `bottom`
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"neutral": "XY"}}),
    ));
    assert!(close(volume(&r, &mut s), drafted(H, t), 1e-6));
    // the XY plane lifted by 8: the body keeps its size at z = 8
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"neutral_offset": 8}}),
    ));
    let lifted = {
        // above z = 8 it narrows, below it widens: the section is (A - 2 (z - 8) t)(B - 2 (z - 8) t)
        let integral = |a: f64, b: f64| {
            let f = |z: f64| {
                let u = z - 8.0;
                A * B * z - (A + B) * t * u * u + 4.0 / 3.0 * t * t * u * u * u
            };
            f(b) - f(a)
        };
        integral(0.0, H)
    };
    assert!(
        close(volume(&r, &mut s), lifted, 1e-6),
        "{}",
        volume(&r, &mut s)
    );
    // a flat face of the part as the neutral plane: the bottom
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"neutral_offset": 0, "neutral_face": {"where": {"facing": "bottom"}}}}),
    ));
    assert!(close(volume(&r, &mut s), drafted(H, t), 1e-6));
    // a plane that does not exist
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"neutral_face": null, "neutral": "Nowhere"}}),
    ));
    assert!(first_error(&r, &mut s).contains("no neutral plane called `Nowhere`"));
}

#[test]
fn the_pull_direction_and_a_negative_angle_change_the_lean() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let t = 5.0_f64.to_radians().tan();
    // pulled down, the bottom plane is where it narrows from; neutral top: narrows going down
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_draft",
        json!({"faces": sides(), "angle_deg": 5, "pull_direction": "-z", "neutral": "bottom"}),
    ))["feature"]
        .clone();
    // pull -z with `bottom` meaning the lowest point along -z, that is the top of the part: it
    // keeps its size and the body narrows downwards
    let down = A * B * H - (A + B) * t * H * H + 4.0 / 3.0 * t * t * H * H * H;
    assert!(close(volume(&r, &mut s), down, 1e-6));
    assert!(near(top_area(&r, &mut s), A * B));
    // a vector as the direction, and a negative angle widening going up
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"pull_direction": [0, 0, 2], "angle_deg": -5}}),
    ));
    let widening = A * B * H + (A + B) * t * H * H + 4.0 / 3.0 * t * t * H * H * H;
    assert!(close(volume(&r, &mut s), widening, 1e-6));
}

#[test]
fn a_draft_is_found_again_when_the_part_changes_and_saves() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_draft",
        json!({"faces": sides(), "angle_deg": 5}),
    ));
    let t = 5.0_f64.to_radians().tan();
    set_h(&r, &mut s, 30.0);
    assert_eq!(errors(&r, &mut s), json!([]));
    assert!(close(volume(&r, &mut s), drafted(30.0, t), 1e-6));
    let mut u = round_trip(&r, &mut s, "draft");
    assert!(close(volume(&r, &mut u), drafted(30.0, t), 1e-6));
    set_h(&r, &mut u, 25.0);
    assert!(close(volume(&r, &mut u), drafted(25.0, t), 1e-6));
    // undo: the height, then the draft
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), drafted(H, t)));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), BOX));
}

#[test]
fn faces_that_cannot_be_drafted_say_why_in_english() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    // no faces
    let v = run(&r, &mut s, "feature.add_draft", json!({"faces": []}));
    assert_eq!(code(&v), "invalid_input");
    // the top is perpendicular to the pull direction
    let v = run(
        &r,
        &mut s,
        "feature.add_draft",
        json!({"faces": [{"where": {"facing": "top"}}], "angle_deg": 5}),
    );
    assert_eq!(v["ok"], true);
    assert!(
        first_error(&r, &mut s).contains("perpendicular to the pull direction"),
        "{}",
        first_error(&r, &mut s)
    );
    assert!(near(volume(&r, &mut s), BOX));
    // angles
    for (angle, text) in [(0, "between 0 and 89"), (95, "between 0 and 89")] {
        let (r, mut s) = setup();
        block(&r, &mut s);
        ok(&run(
            &r,
            &mut s,
            "feature.add_draft",
            json!({"faces": sides(), "angle_deg": angle}),
        ));
        assert!(first_error(&r, &mut s).contains(text));
    }
    // a pull direction that is not one
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_draft",
        json!({"faces": sides(), "pull_direction": "up"}),
    ));
    assert!(first_error(&r, &mut s).contains("pull direction must be"));
}

// ------------------------------------------------------------------ split

#[test]
fn splitting_at_a_plane_gives_two_bodies_with_the_volumes_of_the_halves() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_split",
        json!({"plane": "XY", "offset": 8}),
    ));
    let m = measure(&r, &mut s);
    let bodies = m["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 2);
    // the part above keeps the name, the part below is new
    assert!(near(
        bodies[0]["volume"].as_f64().unwrap(),
        A * B * (H - 8.0)
    ));
    assert!(near(bodies[1]["volume"].as_f64().unwrap(), A * B * 8.0));
    assert!(near(m["total_volume"].as_f64().unwrap(), BOX));
}

#[test]
fn keeping_one_side_drops_the_other() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_split",
        json!({"plane": "XY", "offset": 8, "keep": "above"}),
    ))["feature"]
        .clone();
    assert_eq!(body_count(&r, &mut s), 1);
    assert!(near(volume(&r, &mut s), A * B * (H - 8.0)));
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"keep": "below"}}),
    ));
    assert!(near(volume(&r, &mut s), A * B * 8.0));
    // the YZ plane at x = 10: above is the +x side
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"plane": "YZ", "offset": 10, "keep": "above"}}),
    ));
    assert!(near(volume(&r, &mut s), (A - 10.0) * B * H));
    // XZ's normal points to -y, so above is the front: y from 0 to 12
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"plane": "XZ", "offset": -12, "keep": "above"}}),
    ));
    assert!(near(volume(&r, &mut s), A * 12.0 * H));
}

#[test]
fn a_split_follows_the_part_and_a_work_plane() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 12, "name": "Cut"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_split",
        json!({"plane": "Cut", "keep": "both"}),
    ));
    assert_eq!(body_count(&r, &mut s), 2);
    assert!(near(volume(&r, &mut s), BOX));
    set_h(&r, &mut s, 50.0);
    assert_eq!(errors(&r, &mut s), json!([]));
    let m = measure(&r, &mut s);
    assert!(near(
        m["bodies"][0]["volume"].as_f64().unwrap(),
        A * B * 38.0
    ));
    assert!(near(
        m["bodies"][1]["volume"].as_f64().unwrap(),
        A * B * 12.0
    ));
}

#[test]
fn a_split_is_saved_undone_and_only_cuts_the_body_named() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 10, "b": 10, "c": 10, "origin": [100, 0, 0], "operation": "new", "body_name": "Pin"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_split",
        json!({"plane": "XY", "offset": 5, "body_name": "Pin"}),
    ));
    assert_eq!(body_count(&r, &mut s), 3);
    assert!(near(volume(&r, &mut s), BOX + 1000.0));
    let mut t = round_trip(&r, &mut s, "split");
    assert_eq!(body_count(&r, &mut t), 3);
    assert!(near(volume(&r, &mut t), BOX + 1000.0));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(body_count(&r, &mut s), 2);
    // without a name, both bodies are cut by a plane through both
    ok(&run(
        &r,
        &mut s,
        "feature.add_split",
        json!({"plane": "XY", "offset": 5}),
    ));
    assert_eq!(body_count(&r, &mut s), 4);
}

#[test]
fn a_split_that_misses_or_names_nothing_is_a_clear_error() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    for (set, text) in [
        (
            json!({"plane": "XY", "offset": 99}),
            "does not cut through the body",
        ),
        (json!({"plane": "Nope"}), "there is no plane called `Nope`"),
        (
            json!({"plane": "XY", "offset": 5, "body_name": "Ghost"}),
            "there is no body called `Ghost`",
        ),
    ] {
        let (r, mut s) = setup();
        block(&r, &mut s);
        ok(&run(&r, &mut s, "feature.add_split", set));
        let msg = first_error(&r, &mut s);
        assert!(msg.contains(text), "{msg}");
        assert!(near(volume(&r, &mut s), BOX));
        assert_eq!(body_count(&r, &mut s), 1);
    }
    // an unknown keep is refused when it is given
    let v = run(
        &r,
        &mut s,
        "feature.add_split",
        json!({"plane": "XY", "keep": "middle"}),
    );
    assert_eq!(code(&v), "invalid_input");
}

// ------------------------------------------------------------------ thicken

#[test]
fn thickening_the_top_face_outward_gives_a_slab_of_area_times_thickness() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_thicken",
        json!({"faces": [{"where": {"facing": "top"}}], "thickness": 3}),
    );
    assert_eq!(ok(&v)["references"], 1, "{v}");
    // a body of its own by default
    assert_eq!(body_count(&r, &mut s), 2);
    assert!(near(volume(&r, &mut s), BOX + A * B * 3.0));
    let m = measure(&r, &mut s);
    let slab = &m["bodies"][1];
    // it sits on top, outside the material
    assert!(close(slab["bbox"]["min"][2].as_f64().unwrap(), H, 1e-6));
    assert!(close(
        slab["bbox"]["max"][2].as_f64().unwrap(),
        H + 3.0,
        1e-6
    ));
}

#[test]
fn join_makes_a_boss_cut_makes_a_pocket_and_both_shares_the_thickness() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_thicken",
        json!({"faces": [{"where": {"facing": "top"}}], "thickness": 3, "operation": "join"}),
    ))["feature"]
        .clone();
    assert_eq!(body_count(&r, &mut s), 1);
    assert!(near(volume(&r, &mut s), BOX + A * B * 3.0));
    // inward cut: a 4 mm deep layer taken off the top
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"operation": "cut", "direction": "inward", "thickness": 4}}),
    ));
    assert!(near(volume(&r, &mut s), BOX - A * B * 4.0));
    // both ways, joined: only the outer half adds material
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"operation": "join", "direction": "both", "thickness": 6}}),
    ));
    assert!(near(volume(&r, &mut s), BOX + A * B * 3.0));
    // both ways, as a body of its own: the slab is the whole 6 mm
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"operation": "new"}}),
    ));
    assert!(near(volume(&r, &mut s), BOX + A * B * 6.0));
}

#[test]
fn several_faces_each_get_a_slab_and_outward_means_out_of_the_material() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_thicken",
        json!({"faces": [{"where": {"facing": "left"}}, {"where": {"facing": "bottom"}}],
               "thickness": 2, "operation": "join"}),
    ));
    // a slab 2 thick on the x = 0 face (30 x 20) and on the z = 0 face (40 x 30); where they
    // overlap in the corner they share nothing, as the left slab runs from x = -2 to 0 and the
    // bottom slab from z = -2 to 0 over x from 0 to 40
    assert!(near(volume(&r, &mut s), BOX + 2.0 * B * H + 2.0 * A * B));
    let bb = &measure(&r, &mut s)["bodies"][0]["bbox"];
    assert!(close(bb["min"][0].as_f64().unwrap(), -2.0, 1e-6));
    assert!(close(bb["min"][2].as_f64().unwrap(), -2.0, 1e-6));
}

#[test]
fn a_thickened_face_follows_the_part_and_is_saved_and_undone() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_thicken",
        json!({"faces": [{"where": {"facing": "top"}}], "thickness": 3, "operation": "join"}),
    ));
    set_h(&r, &mut s, 33.0);
    assert_eq!(errors(&r, &mut s), json!([]));
    assert!(near(volume(&r, &mut s), A * B * 36.0));
    let bb = &measure(&r, &mut s)["bodies"][0]["bbox"];
    assert!(close(bb["max"][2].as_f64().unwrap(), 36.0, 1e-6));
    let mut t = round_trip(&r, &mut s, "thicken");
    assert!(near(volume(&r, &mut t), A * B * 36.0));
    // undo: the height, then the thickening
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), A * B * (H + 3.0)));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), BOX));
}

#[test]
fn thicken_refuses_curved_faces_empty_picks_and_bad_numbers() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 20}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_thicken",
        json!({"faces": [{"where": {"type": "cylinder"}}], "thickness": 1}),
    ));
    let msg = first_error(&r, &mut s);
    assert!(msg.contains("only flat faces can be thickened"), "{msg}");
    assert_eq!(body_count(&r, &mut s), 1);

    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(&r, &mut s, "feature.add_thicken", json!({"faces": []}));
    assert_eq!(code(&v), "invalid_input");
    let top = json!([{"where": {"facing": "top"}}]);
    for (set, text) in [
        (
            json!({"faces": top, "thickness": 0}),
            "thickness must be positive",
        ),
        (
            json!({"faces": top, "thickness": -2}),
            "thickness must be positive",
        ),
    ] {
        let (r, mut s) = setup();
        block(&r, &mut s);
        ok(&run(&r, &mut s, "feature.add_thicken", set));
        assert!(first_error(&r, &mut s).contains(text));
        assert_eq!(body_count(&r, &mut s), 1);
    }
    let v = run(
        &r,
        &mut s,
        "feature.add_thicken",
        json!({"faces": top, "direction": "sideways"}),
    );
    assert_eq!(code(&v), "invalid_input");
}

#[test]
fn the_new_features_are_known_types_with_schemas_that_explain_the_picks() {
    let (r, mut s) = setup();
    let list = ok(&run(&r, &mut s, "commands.list", json!({}))).clone();
    let text = list.to_string();
    for name in [
        "feature.add_draft",
        "feature.add_split",
        "feature.add_thicken",
    ] {
        assert!(text.contains(name), "{name} is not registered");
    }
    assert!(text.contains("model.faces"));
    assert!(text.contains("reference face"));
    assert!(text.contains("radius_end"));
}
