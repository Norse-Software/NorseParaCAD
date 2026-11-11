#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Ellipses, and the editing of what is drawn (offset, trim, extend, split,
//! mirror, patterns, move, copy, rotate, scale, fillet, chamfer), through the
//! commands. Every expected number is worked out here from geometry formulas.

mod common;

use std::f64::consts::PI;

use common::near;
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
    let made = r.call(&mut s, "part.new", json!({})).0;
    assert_eq!(made["ok"], json!(true));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

/// The result of a call that must have worked.
fn call(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    let v = run(r, s, name, args);
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

/// The error message of a call that must have been refused.
fn refused(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> String {
    let v = run(r, s, name, args);
    assert_eq!(v["ok"], json!(false), "{name} should be refused: {v}");
    assert_eq!(v["error"]["code"], json!("invalid_input"), "{v}");
    v["error"]["message"].as_str().unwrap().to_owned()
}

fn ids(v: &Value, key: &str) -> Vec<u64> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect()
}

fn new_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    call(r, s, "sketch.new", json!({}))["sketch"]
        .as_i64()
        .unwrap()
}

fn info(r: &CommandRegistry, s: &mut Session, sk: i64) -> Value {
    call(r, s, "sketch.info", json!({"sketch": sk}))
}

fn entity(info: &Value, id: u64) -> Value {
    info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"].as_u64() == Some(id))
        .unwrap_or_else(|| panic!("no entity {id} in {info}"))
        .clone()
}

fn gone(info: &Value, id: u64) -> bool {
    !info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["id"].as_u64() == Some(id))
}

fn of_kind(info: &Value, kind: &str) -> Vec<Value> {
    info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .cloned()
        .collect()
}

fn xy(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn dof(info: &Value) -> u64 {
    info["status"]["degrees_of_freedom"].as_u64().unwrap()
}

fn regions(r: &CommandRegistry, s: &mut Session, sk: i64) -> Vec<f64> {
    call(r, s, "part.regions", json!({"sketch": sk}))["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["area"].as_f64().unwrap())
        .collect()
}

fn has_area(areas: &[f64], want: f64) -> bool {
    areas
        .iter()
        .any(|a| (a - want).abs() < 1e-4 * want.max(1.0))
}

fn extrude(r: &CommandRegistry, s: &mut Session, sk: i64, h: f64) {
    let e = call(
        r,
        s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": h}),
    );
    assert_eq!(e["built"], json!(true), "{e}");
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    num(&call(r, s, "part.measure", json!({}))["total_volume"])
}

fn constraint_kinds(info: &Value) -> Vec<String> {
    info["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["kind"].as_str().unwrap().to_owned())
        .collect()
}

fn add_circle(r: &CommandRegistry, s: &mut Session, sk: i64, c: [f64; 2], radius: f64) -> u64 {
    call(
        r,
        s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": c, "radius": radius}),
    )["entities"][0]
        .as_u64()
        .unwrap()
}

fn add_line(r: &CommandRegistry, s: &mut Session, sk: i64, a: [f64; 2], b: [f64; 2]) -> u64 {
    call(
        r,
        s,
        "sketch.add_line",
        json!({"sketch": sk, "from": a, "to": b}),
    )["entities"][0]
        .as_u64()
        .unwrap()
}

fn rect(r: &CommandRegistry, s: &mut Session, sk: i64, a: [f64; 2], b: [f64; 2]) -> Vec<u64> {
    ids(
        &call(
            r,
            s,
            "sketch.add_rectangle",
            json!({"sketch": sk, "corner1": a, "corner2": b}),
        ),
        "entities",
    )
}

fn length(info: &Value, id: u64) -> f64 {
    num(&entity(info, id)["length"])
}

// ===================================================================== ellipse

#[test]
fn an_ellipse_has_five_degrees_of_freedom_and_the_area_of_pi_a_b() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    // a circle has three, the origin none
    add_circle(&r, &mut s, sk, [40.0, 0.0], 3.0);
    assert_eq!(dof(&info(&r, &mut s, sk)), 3);
    let made = call(
        &r,
        &mut s,
        "sketch.add_ellipse",
        json!({"sketch": sk, "center": [3, 2], "major_radius": 10, "minor_radius": 6, "rotation_deg": 30}),
    );
    assert_eq!(made["status"]["degrees_of_freedom"], json!(8), "3 + 5");
    let e = ids(&made, "entities")[0];
    assert_eq!(
        ids(&made, "points").len(),
        2,
        "centre and the end of the major axis"
    );
    let i = info(&r, &mut s, sk);
    let d = entity(&i, e);
    assert!(near(num(&d["major_radius"]), 10.0));
    assert!(near(num(&d["minor_radius"]), 6.0));
    assert!(near(num(&d["rotation_deg"]), 30.0));
    assert_eq!(xy(&d["center"]), [3.0, 2.0]);
    // the two areas: the circle and the ellipse
    let areas = regions(&r, &mut s, sk);
    assert!(has_area(&areas, PI * 10.0 * 6.0), "{areas:?}");
    assert!(has_area(&areas, PI * 9.0), "{areas:?}");
    // an extruded ellipse: pi a b h
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    call(
        &r,
        &mut s,
        "sketch.add_ellipse",
        json!({"sketch": sk, "center": [3, 2], "major_radius": 10, "minor_radius": 6, "rotation_deg": 30}),
    );
    extrude(&r, &mut s, sk, 7.0);
    assert!(near(volume(&r, &mut s), PI * 10.0 * 6.0 * 7.0));
}

#[test]
fn an_ellipse_is_dimensioned_with_its_two_radii_and_held_by_them() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let made = call(
        &r,
        &mut s,
        "sketch.add_ellipse",
        json!({"sketch": sk, "center": [5, 5], "major_radius": 9, "minor_radius": 4}),
    );
    let e = ids(&made, "entities")[0];
    let pts = ids(&made, "points");
    let a = call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius_major", "entities": [e], "value": 12}),
    );
    assert_eq!(a["name"], json!("d1"));
    let b = call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius_minor", "entities": [e], "value": 5}),
    );
    assert_eq!(b["status"]["degrees_of_freedom"], json!(3), "five less two");
    call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "fix", "points": [pts[0]]}),
    );
    // the centre fixed leaves only the turn of the major axis
    let c = call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_y", "points": [pts[0], pts[1]], "value": 0}),
    );
    assert_eq!(c["status"]["degrees_of_freedom"], json!(0));
    assert_eq!(c["status"]["fully_constrained"], json!(true));
    let i = info(&r, &mut s, sk);
    let d = entity(&i, e);
    assert!(near(num(&d["major_radius"]), 12.0));
    assert!(near(num(&d["minor_radius"]), 5.0));
    assert!(near(num(&d["rotation_deg"]), 0.0));
    assert!(has_area(&regions(&r, &mut s, sk), PI * 12.0 * 5.0));
    // a dimension can be changed, and the ellipse follows
    call(
        &r,
        &mut s,
        "sketch.set_dimension",
        json!({"sketch": sk, "constraint": a["constraint"], "value": 20}),
    );
    assert!(has_area(&regions(&r, &mut s, sk), PI * 20.0 * 5.0));
}

#[test]
fn a_minor_radius_made_longer_than_the_major_still_gives_the_right_ellipse() {
    // the solver may leave the "minor" radius larger: the shape is still pi a b
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let made = call(
        &r,
        &mut s,
        "sketch.add_ellipse",
        json!({"sketch": sk, "center": [0, 0], "major_radius": 10, "minor_radius": 4, "rotation_deg": 20}),
    );
    let e = ids(&made, "entities")[0];
    call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius_minor", "entities": [e], "value": 15}),
    );
    assert!(has_area(&regions(&r, &mut s, sk), PI * 10.0 * 15.0));
    extrude(&r, &mut s, sk, 2.0);
    assert!(near(volume(&r, &mut s), PI * 10.0 * 15.0 * 2.0));
}

#[test]
fn an_ellipse_is_refused_when_it_makes_no_sense() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let bad = |s: &mut Session, args: Value| refused(&r, s, "sketch.add_ellipse", args);
    let m = bad(
        &mut s,
        json!({"sketch": sk, "center": [0, 0], "major_radius": 3, "minor_radius": 5}),
    );
    assert!(m.contains("larger than `major_radius`"), "{m}");
    assert!(
        bad(
            &mut s,
            json!({"sketch": sk, "center": [0, 0], "major_radius": 0, "minor_radius": 0})
        )
        .contains("positive")
    );
    assert!(
        bad(
            &mut s,
            json!({"sketch": sk, "center": [0, 0], "major_radius": 3, "minor_radius": -1})
        )
        .contains("positive")
    );
    assert!(
        bad(
            &mut s,
            json!({"sketch": sk, "center": [0, 0], "major_radius": 3})
        )
        .contains("minor_radius")
    );
    let m = refused(
        &r,
        &mut s,
        "sketch.add_elliptic_arc",
        json!({"sketch": sk, "center": [0, 0], "major_radius": 5, "minor_radius": 3, "start_deg": 10, "end_deg": 370}),
    );
    assert!(m.contains("whole turn"), "{m}");
    // radius and diameter are for round things; the ellipse has its own two kinds
    let e = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_ellipse",
            json!({"sketch": sk, "center": [0, 0], "major_radius": 5, "minor_radius": 3}),
        ),
        "entities",
    )[0];
    let c = add_circle(&r, &mut s, sk, [20.0, 0.0], 2.0);
    let m = refused(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius", "entities": [e], "value": 2}),
    );
    assert!(m.contains(&format!("{e} is a ellipse")), "{m}");
    let m = refused(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius_major", "entities": [c], "value": 2}),
    );
    assert!(m.contains(&format!("{c} is a circle")), "{m}");
    refused(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "tangent", "entities": [e, c]}),
    );
    // nothing of the refused calls was kept
    assert_eq!(of_kind(&info(&r, &mut s, sk), "ellipse").len(), 1);
}

#[test]
fn an_elliptic_arc_closed_by_a_line_bounds_half_an_ellipse() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let made = call(
        &r,
        &mut s,
        "sketch.add_elliptic_arc",
        json!({"sketch": sk, "center": [0, 0], "major_radius": 10, "minor_radius": 4, "start_deg": 0, "end_deg": 180}),
    );
    // seven: an ellipse's five and the two angles of the arc
    assert_eq!(made["status"]["degrees_of_freedom"], json!(7));
    let arc = ids(&made, "entities")[0];
    let pts = ids(&made, "points");
    assert_eq!(pts.len(), 4, "centre, major end, start, end");
    let i = info(&r, &mut s, sk);
    let d = entity(&i, arc);
    assert!(near(num(&d["start_deg"]), 0.0));
    assert!(near(num(&d["end_deg"]), 180.0));
    // the line between the arc's two ends, welded to them
    let line = add_line(&r, &mut s, sk, [10.0, 0.0], [-10.0, 0.0]);
    let areas = regions(&r, &mut s, sk);
    assert!(
        has_area(&areas, PI * 10.0 * 4.0 / 2.0),
        "{areas:?} (line {line})"
    );
    extrude(&r, &mut s, sk, 3.0);
    assert!(near(volume(&r, &mut s), PI * 10.0 * 4.0 / 2.0 * 3.0));
}

#[test]
fn an_elliptic_arc_turned_a_quarter_bounds_the_same_area() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    call(
        &r,
        &mut s,
        "sketch.add_elliptic_arc",
        json!({"sketch": sk, "center": [2, 3], "major_radius": 10, "minor_radius": 4,
               "rotation_deg": 90, "start_deg": 0, "end_deg": 180}),
    );
    // the ends are at 90 degrees round: (2, 13) and (2, -7)
    add_line(&r, &mut s, sk, [2.0, 13.0], [2.0, -7.0]);
    assert!(has_area(&regions(&r, &mut s, sk), PI * 10.0 * 4.0 / 2.0));
}

#[test]
fn a_point_can_be_held_on_an_ellipse_and_a_circle_made_concentric_with_it() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let e = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_ellipse",
            json!({"sketch": sk, "center": [10, 10], "major_radius": 8, "minor_radius": 3, "rotation_deg": 40}),
        ),
        "entities",
    )[0];
    let p = call(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [14, 11]}),
    )["points"][0]
        .as_u64()
        .unwrap();
    call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "point_on", "points": [p], "entities": [e]}),
    );
    let i = info(&r, &mut s, sk);
    let pt = i["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["id"].as_u64() == Some(p))
        .unwrap();
    let [px, py] = xy(&pt["at"]);
    // in the ellipse's own axes the point satisfies u^2/a^2 + v^2/b^2 = 1
    // (nothing else holds the ellipse, so the solver may have turned, moved or resized it to meet the point: read it back)
    let d = entity(&i, e);
    let (cx, cy) = (xy(&d["center"])[0], xy(&d["center"])[1]);
    let (a, b) = (num(&d["major_radius"]), num(&d["minor_radius"]));
    let rot = num(&d["rotation_deg"]).to_radians();
    let (dx, dy) = (px - cx, py - cy);
    let u = dx * rot.cos() + dy * rot.sin();
    let v = -dx * rot.sin() + dy * rot.cos();
    assert!(
        ((u / a).powi(2) + (v / b).powi(2) - 1.0).abs() < 1e-6,
        "{u} {v}"
    );
    let c = add_circle(&r, &mut s, sk, [0.0, 0.0], 2.0);
    call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "concentric", "entities": [c, e]}),
    );
    let i = info(&r, &mut s, sk);
    let (cc, ec) = (xy(&entity(&i, c)["center"]), xy(&entity(&i, e)["center"]));
    assert!(near(cc[0], ec[0]) && near(cc[1], ec[1]), "{cc:?} {ec:?}");
    assert!(
        near(num(&entity(&i, c)["radius"]), 2.0),
        "the circle keeps its size"
    );
}

#[test]
fn dragging_an_ellipse_keeps_its_dimensions() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let made = call(
        &r,
        &mut s,
        "sketch.add_ellipse",
        json!({"sketch": sk, "center": [0, 0], "major_radius": 8, "minor_radius": 3}),
    );
    let e = ids(&made, "entities")[0];
    let pts = ids(&made, "points");
    for (k, v) in [("radius_major", 8.0), ("radius_minor", 3.0)] {
        call(
            &r,
            &mut s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": k, "entities": [e], "value": v}),
        );
    }
    // drag the end of the major axis far away: the ellipse turns, the radii hold
    let m = call(
        &r,
        &mut s,
        "sketch.move_point",
        json!({"sketch": sk, "point": pts[1], "to": [0, 30]}),
    );
    assert_eq!(m["status"]["solved"], json!(true));
    let d = entity(&info(&r, &mut s, sk), e);
    assert!(near(num(&d["major_radius"]), 8.0) && near(num(&d["minor_radius"]), 3.0));
    assert!(near(num(&d["rotation_deg"]).rem_euclid(360.0), 90.0), "{d}");
}

// ====================================================================== offset

#[test]
fn a_rectangle_offset_inside_by_two_is_the_rectangle_16_by_6() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [0.0, 0.0], [20.0, 10.0]);
    let made = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": lines, "distance": 2, "side": "inside"}),
    );
    let new = ids(&made, "entities");
    assert_eq!(new.len(), 4);
    let i = info(&r, &mut s, sk);
    let mut lens: Vec<f64> = new.iter().map(|&e| length(&i, e)).collect();
    lens.sort_by(f64::total_cmp);
    assert!(
        lens.iter()
            .zip([6.0, 6.0, 16.0, 16.0])
            .all(|(a, b)| near(*a, b)),
        "{lens:?}"
    );
    // the copy is closed: its inside is a region of 16 x 6, and the ring is the rest
    let areas = regions(&r, &mut s, sk);
    assert!(has_area(&areas, 16.0 * 6.0), "{areas:?}");
    assert!(has_area(&areas, 200.0 - 96.0), "{areas:?}");
    // the originals are untouched
    for l in lines {
        assert!(near(
            length(&i, l),
            if length(&i, l) > 15.0 { 20.0 } else { 10.0 }
        ));
    }
    // and the copy is its own profile: take away the originals and extrude it
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [0.0, 0.0], [20.0, 10.0]);
    call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": lines, "distance": 2, "side": "inside"}),
    );
    for l in lines {
        call(
            &r,
            &mut s,
            "sketch.remove_entity",
            json!({"sketch": sk, "entity": l}),
        );
    }
    extrude(&r, &mut s, sk, 5.0);
    assert!(near(volume(&r, &mut s), 16.0 * 6.0 * 5.0));
}

#[test]
fn a_rectangle_offset_outside_by_two_is_24_by_14() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [0.0, 0.0], [20.0, 10.0]);
    call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": lines, "distance": 2, "side": "outside"}),
    );
    let areas = regions(&r, &mut s, sk);
    assert!(has_area(&areas, 24.0 * 14.0 - 200.0), "{areas:?}");
    assert!(has_area(&areas, 200.0), "{areas:?}");
    // both sides at once: eight new lines, and three nested regions
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [0.0, 0.0], [20.0, 10.0]);
    let made = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": lines, "distance": 2, "side": "both"}),
    );
    assert_eq!(ids(&made, "entities").len(), 8);
    let areas = regions(&r, &mut s, sk);
    assert!(
        has_area(&areas, 96.0) && has_area(&areas, 104.0) && has_area(&areas, 136.0),
        "{areas:?}"
    );
}

#[test]
fn a_circle_offset_gains_or_loses_the_distance_in_radius() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [4.0, 4.0], 5.0);
    let out = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [c], "distance": 1.5, "side": "outside"}),
    );
    let inn = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [c], "distance": 1.5, "side": "inside"}),
    );
    let i = info(&r, &mut s, sk);
    let (o, n) = (
        entity(&i, ids(&out, "entities")[0]),
        entity(&i, ids(&inn, "entities")[0]),
    );
    assert!(near(num(&o["radius"]), 6.5) && near(num(&n["radius"]), 3.5));
    assert_eq!(
        (xy(&o["center"]), xy(&n["center"])),
        ([4.0, 4.0], [4.0, 4.0])
    );
    // a circle cannot be offset inside by its radius or more
    let m = refused(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [c], "distance": 5, "side": "inside"}),
    );
    assert!(
        m.contains(&format!("circle {c}")) && m.contains("radius"),
        "{m}"
    );
    refused(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [c], "distance": 7, "side": "inside"}),
    );
    // as construction geometry, with the other spelling of the flag
    let k = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [c], "distance": 1, "side": "outside", "keep_construction": true}),
    );
    let kid = ids(&k, "entities")[0];
    assert_eq!(
        entity(&info(&r, &mut s, sk), kid)["construction"],
        json!(true)
    );
}

#[test]
fn a_slot_offset_inside_and_outside_keeps_its_arcs_concentric() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    // 20 long between centres, 10 wide: lines and half circles of radius 5
    let slot = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_slot",
            json!({"sketch": sk, "from": [0, 0], "to": [20, 0], "width": 10}),
        ),
        "entities",
    );
    let made = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": slot, "distance": 2, "side": "inside"}),
    );
    let new = ids(&made, "entities");
    assert_eq!(new.len(), 4);
    let i = info(&r, &mut s, sk);
    let arcs: Vec<Value> = new
        .iter()
        .map(|&e| entity(&i, e))
        .filter(|e| e["kind"] == "arc")
        .collect();
    assert_eq!(arcs.len(), 2);
    for a in &arcs {
        assert!(near(num(&a["radius"]), 3.0));
    }
    // centres stay at (0,0) and (20,0)
    let mut cx: Vec<f64> = arcs.iter().map(|a| xy(&a["center"])[0]).collect();
    cx.sort_by(f64::total_cmp);
    assert!(near(cx[0], 0.0) && near(cx[1], 20.0));
    // the slot of width 6: 20 * 6 + pi * 3^2
    let areas = regions(&r, &mut s, sk);
    assert!(has_area(&areas, 20.0 * 6.0 + PI * 9.0), "{areas:?}");
    // outside by 3: width 16
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let slot = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_slot",
            json!({"sketch": sk, "from": [0, 0], "to": [20, 0], "width": 10}),
        ),
        "entities",
    );
    call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": slot, "distance": 3, "side": "outside"}),
    );
    // the ring between the offset slot (width 16) and the original (width 10)
    let ring = (20.0 * 16.0 + PI * 64.0) - (20.0 * 10.0 + PI * 25.0);
    let areas = regions(&r, &mut s, sk);
    assert!(has_area(&areas, ring), "{areas:?}");
}

#[test]
fn an_offset_that_would_collapse_something_is_refused_and_names_it() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let slot = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_slot",
            json!({"sketch": sk, "from": [0, 0], "to": [20, 0], "width": 10}),
        ),
        "entities",
    );
    let before = info(&r, &mut s, sk);
    // an arc of radius 5 cannot lose 5 or more
    for d in [5.0, 6.0] {
        let m = refused(
            &r,
            &mut s,
            "sketch.offset",
            json!({"sketch": sk, "entities": slot, "distance": d, "side": "inside"}),
        );
        assert!(
            m.contains("collapse") && m.contains("arc") && m.contains("radius 5"),
            "{m}"
        );
    }
    assert_eq!(
        info(&r, &mut s, sk)["entities"],
        before["entities"],
        "nothing was drawn"
    );
    // a rectangle 20 x 10 cannot go in by 5 or more: its short sides turn round
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [0.0, 0.0], [20.0, 10.0]);
    for d in [5.0, 6.0] {
        let m = refused(
            &r,
            &mut s,
            "sketch.offset",
            json!({"sketch": sk, "entities": lines, "distance": d, "side": "inside"}),
        );
        assert!(m.contains("squeeze") && m.contains("line"), "{m}");
    }
    // 4.9 still works
    call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": lines, "distance": 4.9, "side": "inside"}),
    );
}

#[test]
fn an_open_chain_offsets_to_the_side_asked_with_corners_joined() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    // an L: (0,0) -> (10,0) -> (10,10); it starts at the origin point, the lowest id
    let pl = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_polyline",
            json!({"sketch": sk, "points": [[0, 0], [10, 0], [10, 10]]}),
        ),
        "entities",
    );
    // left of the walk from the origin is up and to the left: the corner moves to (8, 2)
    let l = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": pl, "distance": 2, "side": "left"}),
    );
    let new = ids(&l, "entities");
    assert_eq!(new.len(), 2);
    let i = info(&r, &mut s, sk);
    let (a, b) = (entity(&i, new[0]), entity(&i, new[1]));
    assert_eq!((xy(&a["from"]), xy(&a["to"])), ([0.0, 2.0], [8.0, 2.0]));
    assert_eq!((xy(&b["from"]), xy(&b["to"])), ([8.0, 2.0], [8.0, 10.0]));
    // right: the corner goes out to (12, -2)
    let rt = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": pl, "distance": 2, "side": "right"}),
    );
    let new = ids(&rt, "entities");
    let i = info(&r, &mut s, sk);
    let (a, b) = (entity(&i, new[0]), entity(&i, new[1]));
    assert_eq!((xy(&a["from"]), xy(&a["to"])), ([0.0, -2.0], [12.0, -2.0]));
    assert_eq!((xy(&b["from"]), xy(&b["to"])), ([12.0, -2.0], [12.0, 10.0]));
    // by a place instead of a side: (5, -5) is right of the walk, (5, 5) left of it
    let t = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": pl, "distance": 1, "toward": [5, -5]}),
    );
    let i = info(&r, &mut s, sk);
    let first = entity(&i, ids(&t, "entities")[0]);
    assert_eq!(xy(&first["from"]), [0.0, -1.0]);
    let t = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": pl, "distance": 1, "toward": [5, 5]}),
    );
    let i = info(&r, &mut s, sk);
    let first = entity(&i, ids(&t, "entities")[0]);
    assert_eq!(xy(&first["from"]), [0.0, 1.0]);
    // inside needs a closed loop
    let m = refused(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": pl, "distance": 1, "side": "inside"}),
    );
    assert!(m.contains("closed"), "{m}");
}

#[test]
fn an_arc_in_a_chain_is_joined_to_the_lines_at_each_side() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    // a half circle of radius 10 about (0,0) from (10,0) over the top to (-10,0), with legs down to y = -5
    let arc = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_arc",
            json!({"sketch": sk, "center": [0, 0], "radius": 10, "start_deg": 0, "end_deg": 180}),
        ),
        "entities",
    )[0];
    let l1 = add_line(&r, &mut s, sk, [10.0, 0.0], [10.0, -5.0]);
    let l2 = add_line(&r, &mut s, sk, [-10.0, 0.0], [-10.0, -5.0]);
    // outside (away from the centre): the arc grows to radius 13, the legs move out to x = +-13
    let made = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [l1, arc, l2], "distance": 3, "toward": [20, 0]}),
    );
    let new = ids(&made, "entities");
    assert_eq!(new.len(), 3);
    let i = info(&r, &mut s, sk);
    let arcs: Vec<Value> = new
        .iter()
        .map(|&e| entity(&i, e))
        .filter(|e| e["kind"] == "arc")
        .collect();
    assert_eq!(arcs.len(), 1);
    assert!(near(num(&arcs[0]["radius"]), 13.0));
    assert!(near(num(&arcs[0]["start_deg"]), 0.0) && near(num(&arcs[0]["end_deg"]), 180.0));
    let mut xs: Vec<f64> = new
        .iter()
        .map(|&e| entity(&i, e))
        .filter(|e| e["kind"] == "line")
        .map(|e| xy(&e["from"])[0])
        .collect();
    xs.sort_by(f64::total_cmp);
    assert!(near(xs[0], -13.0) && near(xs[1], 13.0), "{xs:?}");
    // toward the centre: radius 7, legs at x = +-7
    let made = call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [l1, arc, l2], "distance": 3, "toward": [0, 0]}),
    );
    let i = info(&r, &mut s, sk);
    let arc2 = ids(&made, "entities")
        .into_iter()
        .map(|e| entity(&i, e))
        .find(|e| e["kind"] == "arc")
        .unwrap();
    assert!(near(num(&arc2["radius"]), 7.0));
}

#[test]
fn offset_refuses_what_it_cannot_do() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l = add_line(&r, &mut s, sk, [0.0, 0.0], [10.0, 0.0]);
    let sp = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_spline",
            json!({"sketch": sk, "points": [[0, 5], [5, 8], [10, 5]]}),
        ),
        "entities",
    )[0];
    let e = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_ellipse",
            json!({"sketch": sk, "center": [30, 0], "major_radius": 5, "minor_radius": 3}),
        ),
        "entities",
    )[0];
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.offset",
            json!({"sketch": sk, "entities": [], "distance": 1})
        )
        .contains("at least one")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.offset",
            json!({"sketch": sk, "entities": [l], "distance": 0})
        )
        .contains("positive")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.offset",
            json!({"sketch": sk, "entities": [l], "distance": -2})
        )
        .contains("positive")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.offset",
            json!({"sketch": sk, "entities": [l, 999], "distance": 1})
        )
        .contains("999")
    );
    let m = refused(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [sp], "distance": 1}),
    );
    assert!(m.contains(&format!("spline {sp}")), "{m}");
    let m = refused(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [e], "distance": 1}),
    );
    assert!(m.contains("ellipse"), "{m}");
    // three lines meeting at one point do not form a chain
    let a = add_line(&r, &mut s, sk, [50.0, 0.0], [60.0, 0.0]);
    let b = add_line(&r, &mut s, sk, [50.0, 0.0], [50.0, 10.0]);
    let c = add_line(&r, &mut s, sk, [50.0, 0.0], [40.0, -10.0]);
    let m = refused(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [a, b, c], "distance": 1, "side": "left"}),
    );
    assert!(m.contains("branch"), "{m}");
}

// ======================================================================== trim

#[test]
fn trimming_a_line_inside_a_circle_leaves_the_two_ends_on_the_circle() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [0.0, 0.0], 5.0);
    let l = add_line(&r, &mut s, sk, [-10.0, 0.0], [10.0, 0.0]);
    let made = call(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": l, "at": [0.5, 0.0]}),
    );
    let second = ids(&made, "entities");
    assert_eq!(second.len(), 1, "the line became two");
    let i = info(&r, &mut s, sk);
    let (a, b) = (entity(&i, l), entity(&i, second[0]));
    assert_eq!((xy(&a["from"]), xy(&b["to"])), ([-10.0, 0.0], [10.0, 0.0]));
    assert!(near(xy(&a["to"])[0], -5.0) && near(xy(&b["from"])[0], 5.0));
    assert!(near(length(&i, l), 5.0) && near(length(&i, second[0]), 5.0));
    // the new ends are held on the circle
    let on: Vec<_> = i["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|k| k["kind"] == "point_on" && k["entities"] == json!([c]))
        .collect();
    assert_eq!(on.len(), 2);
    // a piece that now only touches the circle at its end has nothing left to be cut at
    let m = refused(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": second[0], "at": [8.0, 0.0]}),
    );
    assert!(m.contains("nothing to trim"), "{m}");
    assert!(!gone(&info(&r, &mut s, sk), second[0]));
}

#[test]
fn trimming_the_tail_of_a_line_shortens_it_to_the_crossing() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    add_circle(&r, &mut s, sk, [0.0, 0.0], 5.0);
    let l = add_line(&r, &mut s, sk, [-10.0, 0.0], [10.0, 0.0]);
    let made = call(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": l, "at": [8.0, 0.0]}),
    );
    assert!(ids(&made, "entities").is_empty(), "shortened, not split");
    let i = info(&r, &mut s, sk);
    let d = entity(&i, l);
    assert_eq!(xy(&d["from"]), [-10.0, 0.0]);
    assert!(near(xy(&d["to"])[0], 5.0) && near(xy(&d["to"])[1], 0.0));
    // the same from the head, picked on the other side
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    add_circle(&r, &mut s, sk, [0.0, 0.0], 5.0);
    let l = add_line(&r, &mut s, sk, [-10.0, 0.0], [10.0, 0.0]);
    call(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": l, "at": [-8.0, 0.0]}),
    );
    let d = entity(&info(&r, &mut s, sk), l);
    assert!(near(xy(&d["from"])[0], -5.0) && xy(&d["to"]) == [10.0, 0.0]);
    // trimmed from both ends, the line spans the circle's diameter with both ends on it: nothing is left to cut
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    add_circle(&r, &mut s, sk, [0.0, 0.0], 5.0);
    let l = add_line(&r, &mut s, sk, [-10.0, 0.0], [10.0, 0.0]);
    for x in [8.0, -8.0] {
        call(
            &r,
            &mut s,
            "sketch.trim",
            json!({"sketch": sk, "entity": l, "at": [x, 0.0]}),
        );
    }
    let d = entity(&info(&r, &mut s, sk), l);
    assert!(
        near(xy(&d["from"])[0], -5.0) && near(xy(&d["to"])[0], 5.0),
        "{d}"
    );
    let m = refused(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": l, "at": [0.0, 0.0]}),
    );
    assert!(m.contains("nothing to trim"), "{m}");
}

#[test]
fn trimming_a_circle_between_two_crossings_leaves_an_arc() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [0.0, 0.0], 5.0);
    add_line(&r, &mut s, sk, [-10.0, 0.0], [10.0, 0.0]);
    let made = call(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": c, "at": [0.0, 5.0]}),
    );
    assert_eq!(ids(&made, "changed"), vec![c]);
    let i = info(&r, &mut s, sk);
    let d = entity(&i, c);
    assert_eq!(d["kind"], json!("arc"), "{d}");
    assert!(near(num(&d["radius"]), 5.0));
    // the lower half: from 180 round to 360 degrees
    assert!(near(num(&d["start_deg"]).rem_euclid(360.0), 180.0));
    assert!(near(num(&d["end_deg"]) - num(&d["start_deg"]), 180.0));
    // together with the line it bounds a half disc
    let areas = regions(&r, &mut s, sk);
    assert!(has_area(&areas, PI * 25.0 / 2.0), "{areas:?}");
}

#[test]
fn trimming_the_middle_of_an_arc_makes_two_arcs() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let arc = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_arc",
            json!({"sketch": sk, "center": [0, 0], "radius": 10, "start_deg": 0, "end_deg": 180}),
        ),
        "entities",
    )[0];
    add_line(&r, &mut s, sk, [5.0, -20.0], [5.0, 20.0]);
    add_line(&r, &mut s, sk, [-5.0, -20.0], [-5.0, 20.0]);
    let made = call(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": arc, "at": [0.0, 10.0]}),
    );
    let new = ids(&made, "entities");
    assert_eq!(new.len(), 1);
    let i = info(&r, &mut s, sk);
    let (a, b) = (entity(&i, arc), entity(&i, new[0]));
    // x = 5 is at 60 degrees, x = -5 at 120
    assert!(
        near(num(&a["start_deg"]), 0.0) && near(num(&a["end_deg"]), 60.0),
        "{a}"
    );
    assert!(
        near(num(&b["start_deg"]), 120.0) && near(num(&b["end_deg"]), 180.0),
        "{b}"
    );
    assert!(near(num(&b["radius"]), 10.0));
    // one circle: the pieces are held equal
    assert!(constraint_kinds(&i).contains(&"equal".to_owned()));
}

#[test]
fn trim_drops_what_no_longer_fits_and_says_so() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let a = add_line(&r, &mut s, sk, [-10.0, 3.0], [10.0, 3.0]);
    let b = add_line(&r, &mut s, sk, [-10.0, -3.0], [10.0, -3.0]);
    add_line(&r, &mut s, sk, [0.0, -9.0], [0.0, 9.0]);
    let eq = call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "equal", "entities": [a, b]}),
    );
    let h = call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "horizontal", "entities": [a]}),
    );
    let made = call(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": a, "at": [5.0, 3.0]}),
    );
    let dropped = ids(&made, "dropped_constraints");
    assert!(
        dropped.contains(&eq["constraint"].as_u64().unwrap()),
        "the equal length no longer holds: {made}"
    );
    assert!(
        !dropped.contains(&h["constraint"].as_u64().unwrap()),
        "level still holds"
    );
    // the cut in the middle by picking at the x = 0 crossing... the line is shorter now
    assert!(near(length(&info(&r, &mut s, sk), a), 10.0));
}

#[test]
fn trim_is_refused_when_there_is_nothing_to_cut_against() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l = add_line(&r, &mut s, sk, [0.0, 0.0], [10.0, 0.0]);
    let m = refused(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": l, "at": [5, 0]}),
    );
    assert!(
        m.contains(&format!("line {l}")) && m.contains("nothing to trim"),
        "{m}"
    );
    // a circle with one crossing only
    let c = add_circle(&r, &mut s, sk, [30.0, 0.0], 5.0);
    add_line(&r, &mut s, sk, [30.0, 0.0], [40.0, 0.0]);
    let m = refused(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": c, "at": [30, 5]}),
    );
    assert!(m.contains("two crossings"), "{m}");
    let sp = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_spline",
            json!({"sketch": sk, "points": [[0, 5], [5, 8], [10, 5]]}),
        ),
        "entities",
    )[0];
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.trim",
            json!({"sketch": sk, "entity": sp, "at": [5, 8]})
        )
        .contains("spline")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.trim",
            json!({"sketch": sk, "entity": 999, "at": [5, 8]})
        )
        .contains("999")
    );
    // a place with one number is not a place: refused by the input check, nothing changed
    let bad = run(
        &r,
        &mut s,
        "sketch.trim",
        json!({"sketch": sk, "entity": l, "at": [5]}),
    );
    assert_eq!(bad["ok"], json!(false), "{bad}");
    assert!(near(length(&info(&r, &mut s, sk), l), 10.0));
}

// ====================================================================== extend

#[test]
fn a_line_extends_to_the_wall_it_would_hit() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l = add_line(&r, &mut s, sk, [2.0, 0.0], [8.0, 0.0]);
    add_line(&r, &mut s, sk, [0.0, -5.0], [0.0, 5.0]);
    let wall = add_line(&r, &mut s, sk, [10.0, -5.0], [10.0, 5.0]);
    // by the name of the end
    let made = call(
        &r,
        &mut s,
        "sketch.extend",
        json!({"sketch": sk, "entity": l, "end": "end"}),
    );
    let d = entity(&info(&r, &mut s, sk), l);
    assert_eq!((xy(&d["from"]), xy(&d["to"])), ([2.0, 0.0], [10.0, 0.0]));
    assert!(
        !ids(&made, "constraints").is_empty(),
        "the end is held on the wall {wall}"
    );
    // by a place near the other end
    call(
        &r,
        &mut s,
        "sketch.extend",
        json!({"sketch": sk, "entity": l, "end": [1.0, 3.0]}),
    );
    let d = entity(&info(&r, &mut s, sk), l);
    assert_eq!((xy(&d["from"]), xy(&d["to"])), ([0.0, 0.0], [10.0, 0.0]));
    assert!(near(num(&d["length"]), 10.0));
}

#[test]
fn an_arc_extends_along_its_circle_to_the_nearest_entity() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let arc = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_arc",
            json!({"sketch": sk, "center": [0, 0], "radius": 5, "start_deg": 0, "end_deg": 90}),
        ),
        "entities",
    )[0];
    // x = -3 meets the circle at (-3, 4): 126.87 degrees; y = -3 at (4, -3): -36.87 degrees
    add_line(&r, &mut s, sk, [-3.0, -9.0], [-3.0, 9.0]);
    add_line(&r, &mut s, sk, [-9.0, -3.0], [9.0, -3.0]);
    call(
        &r,
        &mut s,
        "sketch.extend",
        json!({"sketch": sk, "entity": arc, "end": "end"}),
    );
    let d = entity(&info(&r, &mut s, sk), arc);
    let a = (4.0f64).atan2(-3.0).to_degrees();
    assert!(near(num(&d["end_deg"]), a), "{d}");
    call(
        &r,
        &mut s,
        "sketch.extend",
        json!({"sketch": sk, "entity": arc, "end": "start"}),
    );
    let d = entity(&info(&r, &mut s, sk), arc);
    let b = (-3.0f64).atan2(4.0).to_degrees();
    assert!(near(num(&d["start_deg"]), b), "{d}");
    assert!(near(num(&d["radius"]), 5.0));
}

#[test]
fn extend_is_refused_when_nothing_is_in_the_way_or_the_input_is_wrong() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l = add_line(&r, &mut s, sk, [2.0, 0.0], [8.0, 0.0]);
    let m = refused(
        &r,
        &mut s,
        "sketch.extend",
        json!({"sketch": sk, "entity": l, "end": "end"}),
    );
    assert!(
        m.contains("Nothing is in the way") && m.contains(&format!("line {l}")),
        "{m}"
    );
    // a wall behind the end does not count
    add_line(&r, &mut s, sk, [0.0, -5.0], [0.0, 5.0]);
    refused(
        &r,
        &mut s,
        "sketch.extend",
        json!({"sketch": sk, "entity": l, "end": "end"}),
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.extend",
            json!({"sketch": sk, "entity": l, "end": "middle"})
        )
        .contains("middle")
    );
    let c = add_circle(&r, &mut s, sk, [20.0, 0.0], 2.0);
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.extend",
            json!({"sketch": sk, "entity": c, "end": "end"})
        )
        .contains("circle")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.extend",
            json!({"sketch": sk, "entity": 999, "end": "end"})
        )
        .contains("999")
    );
}

// ======================================================================= split

#[test]
fn a_line_splits_in_two_that_share_the_new_point() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [0.0, 0.0], [10.0, 6.0]);
    let before = info(&r, &mut s, sk);
    let made = call(
        &r,
        &mut s,
        "sketch.split",
        json!({"sketch": sk, "entity": lines[0], "at": [4.0, 0.7]}),
    );
    let new = ids(&made, "entities");
    assert_eq!(new.len(), 1);
    let i = info(&r, &mut s, sk);
    let (a, b) = (entity(&i, lines[0]), entity(&i, new[0]));
    assert!(near(num(&a["length"]), 4.0) && near(num(&b["length"]), 6.0));
    assert_eq!(a["points"][1], b["points"][0], "one shared point");
    assert_eq!(xy(&a["to"]), [4.0, 0.0], "on the line, not at the pick");
    // level still, on both pieces
    let horizontals = |i: &Value| {
        constraint_kinds(i)
            .iter()
            .filter(|k| *k == "horizontal")
            .count()
    };
    assert_eq!(horizontals(&i), horizontals(&before) + 1);
    // the outline is the same shape: still one region of 60
    assert!(has_area(&regions(&r, &mut s, sk), 60.0));
}

#[test]
fn an_arc_splits_in_two_with_one_radius() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let arc = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_arc",
            json!({"sketch": sk, "center": [0, 0], "radius": 10, "start_deg": 0, "end_deg": 180}),
        ),
        "entities",
    )[0];
    let made = call(
        &r,
        &mut s,
        "sketch.split",
        json!({"sketch": sk, "entity": arc, "at": [0.0, 30.0]}),
    );
    let new = ids(&made, "entities")[0];
    let i = info(&r, &mut s, sk);
    let (a, b) = (entity(&i, arc), entity(&i, new));
    assert!(near(num(&a["start_deg"]), 0.0) && near(num(&a["end_deg"]), 90.0));
    assert!(near(num(&b["start_deg"]), 90.0) && near(num(&b["end_deg"]), 180.0));
    assert!(near(num(&b["radius"]), 10.0));
    assert_eq!(a["points"][2], b["points"][1]);
    assert!(constraint_kinds(&i).contains(&"equal".to_owned()));
}

#[test]
fn split_is_refused_at_an_end_for_a_circle_and_for_nothing() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l = add_line(&r, &mut s, sk, [0.0, 0.0], [10.0, 0.0]);
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.split",
            json!({"sketch": sk, "entity": l, "at": [0.0, 3.0]})
        )
        .contains("end")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.split",
            json!({"sketch": sk, "entity": l, "at": [30.0, 3.0]})
        )
        .contains("end")
    );
    let c = add_circle(&r, &mut s, sk, [30.0, 0.0], 3.0);
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.split",
            json!({"sketch": sk, "entity": c, "at": [33.0, 0.0]})
        )
        .contains("circle")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.split",
            json!({"sketch": sk, "entity": 999, "at": [1.0, 0.0]})
        )
        .contains("999")
    );
    assert_eq!(
        info(&r, &mut s, sk)["entities"].as_array().unwrap().len(),
        2
    );
}

// ====================================================================== mirror

#[test]
fn a_circle_mirrored_across_a_line_at_x_5_lands_at_the_mirror_place() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [8.0, 3.0], 2.0);
    let axis = add_line(&r, &mut s, sk, [5.0, -10.0], [5.0, 10.0]);
    let made = call(
        &r,
        &mut s,
        "sketch.mirror",
        json!({"sketch": sk, "entities": [c], "axis_line": axis}),
    );
    let new = ids(&made, "entities")[0];
    let d = entity(&info(&r, &mut s, sk), new);
    assert_eq!(xy(&d["center"]), [2.0, 3.0]);
    assert!(near(num(&d["radius"]), 2.0));
    // the sketch's own axes
    let x = call(
        &r,
        &mut s,
        "sketch.mirror",
        json!({"sketch": sk, "entities": [c], "axis_line": "x"}),
    );
    let y = call(
        &r,
        &mut s,
        "sketch.mirror",
        json!({"sketch": sk, "entities": [c], "axis_line": "y"}),
    );
    let i = info(&r, &mut s, sk);
    assert_eq!(
        xy(&entity(&i, ids(&x, "entities")[0])["center"]),
        [8.0, -3.0]
    );
    assert_eq!(
        xy(&entity(&i, ids(&y, "entities")[0])["center"]),
        [-8.0, 3.0]
    );
}

#[test]
fn a_mirror_with_constraints_stays_symmetric_when_the_original_is_dragged() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [8.0, 3.0], 2.0);
    let axis = add_line(&r, &mut s, sk, [5.0, -10.0], [5.0, 10.0]);
    // the axis must stay where it is
    call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "fix", "entities": [axis]}),
    );
    let made = call(
        &r,
        &mut s,
        "sketch.mirror",
        json!({"sketch": sk, "entities": [c], "axis_line": axis, "constrain": true}),
    );
    let new = ids(&made, "entities")[0];
    assert_eq!(
        ids(&made, "constraints").len(),
        2,
        "symmetric centres, equal radii"
    );
    let i = info(&r, &mut s, sk);
    assert!(constraint_kinds(&i).contains(&"symmetric".to_owned()));
    assert!(constraint_kinds(&i).contains(&"equal".to_owned()));
    let centre = entity(&i, c)["points"][0].as_u64().unwrap();
    call(
        &r,
        &mut s,
        "sketch.move_point",
        json!({"sketch": sk, "point": centre, "to": [9, 4]}),
    );
    let i = info(&r, &mut s, sk);
    let d = entity(&i, new);
    assert!(
        near(xy(&d["center"])[0], 1.0) && near(xy(&d["center"])[1], 4.0),
        "{d}"
    );
}

#[test]
fn a_mirrored_arc_keeps_running_counter_clockwise_and_a_line_on_the_axis_is_joined() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    // a quarter arc about (4, 0), from 0 to 90 degrees, and a line from its end down to the axis
    let arc = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_arc",
            json!({"sketch": sk, "center": [4, 0], "radius": 4, "start_deg": 0, "end_deg": 90}),
        ),
        "entities",
    )[0];
    let made = call(
        &r,
        &mut s,
        "sketch.mirror",
        json!({"sketch": sk, "entities": [arc], "axis_line": "y"}),
    );
    let new = ids(&made, "entities")[0];
    let d = entity(&info(&r, &mut s, sk), new);
    assert_eq!(xy(&d["center"]), [-4.0, 0.0]);
    // the quarter from 90 to 180 degrees
    assert!(
        near(num(&d["start_deg"]), 90.0) && near(num(&d["end_deg"]), 180.0),
        "{d}"
    );
    // the end on the axis (0, 4)... the arc's end is at (4, 4)? no: mirror of (4,4) is (-4,4)
    // a line across the axis, mirrored, is joined to its own mirror at the axis crossing
    let line = add_line(&r, &mut s, sk, [0.0, 10.0], [6.0, 10.0]);
    let m = call(
        &r,
        &mut s,
        "sketch.mirror",
        json!({"sketch": sk, "entities": [line], "axis_line": "y"}),
    );
    let i = info(&r, &mut s, sk);
    let (a, b) = (entity(&i, line), entity(&i, ids(&m, "entities")[0]));
    assert_eq!(
        a["points"][0], b["points"][0],
        "the end on the axis is one point"
    );
    assert_eq!(xy(&b["to"]), [-6.0, 10.0]);
}

#[test]
fn a_mirrored_polygon_and_ellipse_come_out_the_right_shape() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let e = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_ellipse",
            json!({"sketch": sk, "center": [10, 4], "major_radius": 6, "minor_radius": 2, "rotation_deg": 30}),
        ),
        "entities",
    )[0];
    let m = call(
        &r,
        &mut s,
        "sketch.mirror",
        json!({"sketch": sk, "entities": [e], "axis_line": "y"}),
    );
    let d = entity(&info(&r, &mut s, sk), ids(&m, "entities")[0]);
    assert_eq!(xy(&d["center"]), [-10.0, 4.0]);
    assert!(near(num(&d["major_radius"]), 6.0) && near(num(&d["minor_radius"]), 2.0));
    // the major axis turned from 30 to 150 degrees
    assert!(
        near(num(&d["rotation_deg"]).rem_euclid(360.0), 150.0),
        "{d}"
    );
    assert!(has_area(&regions(&r, &mut s, sk), PI * 12.0));
}

#[test]
fn mirror_is_refused_for_bad_axes_and_empty_lists() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [8.0, 3.0], 2.0);
    let m = refused(
        &r,
        &mut s,
        "sketch.mirror",
        json!({"sketch": sk, "entities": [c], "axis_line": c}),
    );
    assert!(
        m.contains(&format!("circle {c}")) && m.contains("axis"),
        "{m}"
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.mirror",
            json!({"sketch": sk, "entities": [c], "axis_line": "z"})
        )
        .contains("\"z\"")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.mirror",
            json!({"sketch": sk, "entities": [], "axis_line": "x"})
        )
        .contains("at least one")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.mirror",
            json!({"sketch": sk, "entities": [c], "axis_line": "x", "constrain": true})
        )
        .contains("line")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.mirror",
            json!({"sketch": sk, "entities": [999], "axis_line": "x"})
        )
        .contains("999")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.mirror",
            json!({"sketch": sk, "entities": [c], "axis_line": 999})
        )
        .contains("999")
    );
    assert_eq!(
        info(&r, &mut s, sk)["entities"].as_array().unwrap().len(),
        1
    );
}

// ===================================================================== patterns

#[test]
fn a_linear_pattern_steps_the_copies_along_and_extrudes() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [0.0, 0.0], 2.0);
    let made = call(
        &r,
        &mut s,
        "sketch.pattern_linear",
        json!({"sketch": sk, "entities": [c], "count": 4, "spacing": [10, 0]}),
    );
    let new = ids(&made, "entities");
    assert_eq!(new.len(), 3, "the original and three copies");
    let i = info(&r, &mut s, sk);
    let xs: Vec<f64> = new
        .iter()
        .map(|&e| xy(&entity(&i, e)["center"])[0])
        .collect();
    assert!(
        xs.iter().zip([10.0, 20.0, 30.0]).all(|(a, b)| near(*a, b)),
        "{xs:?}"
    );
    extrude(&r, &mut s, sk, 3.0);
    assert!(near(volume(&r, &mut s), 4.0 * PI * 4.0 * 3.0));
}

#[test]
fn a_linear_pattern_can_be_given_as_a_direction_and_a_distance() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l = add_line(&r, &mut s, sk, [0.0, 0.0], [4.0, 0.0]);
    // direction (3, 4) of length 5, step 10: (6, 8) each time
    let made = call(
        &r,
        &mut s,
        "sketch.pattern_linear",
        json!({"sketch": sk, "entities": [l], "count": 3, "direction": [3, 4], "distance": 10}),
    );
    let i = info(&r, &mut s, sk);
    let new = ids(&made, "entities");
    assert_eq!(xy(&entity(&i, new[0])["from"]), [6.0, 8.0]);
    assert_eq!(xy(&entity(&i, new[1])["from"]), [12.0, 16.0]);
    assert!(near(length(&i, new[1]), 4.0));
}

#[test]
fn a_circular_pattern_of_five_puts_the_centres_72_degrees_apart_on_one_circle() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [10.0, 0.0], 1.0);
    let made = call(
        &r,
        &mut s,
        "sketch.pattern_circular",
        json!({"sketch": sk, "entities": [c], "count": 5, "center": [0, 0]}),
    );
    let new = ids(&made, "entities");
    assert_eq!(new.len(), 4);
    let i = info(&r, &mut s, sk);
    for (k, e) in new.iter().enumerate() {
        let [x, y] = xy(&entity(&i, *e)["center"]);
        let a = (72.0 * (k as f64 + 1.0)).to_radians();
        assert!(near(x.hypot(y), 10.0), "on the circle of radius 10");
        assert!(
            near(x, 10.0 * a.cos()) && near(y, 10.0 * a.sin()),
            "({x}, {y}) at step {k}"
        );
        assert!(near(num(&entity(&i, *e)["radius"]), 1.0));
    }
    extrude(&r, &mut s, sk, 2.0);
    assert!(near(volume(&r, &mut s), 5.0 * PI * 2.0));
}

#[test]
fn a_circular_pattern_over_part_of_a_turn_ends_at_the_full_angle_about_any_point() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [15.0, 5.0], 1.0);
    // about (5, 5), the circle is 10 to the right; four in all over 90 degrees: steps of 30
    let made = call(
        &r,
        &mut s,
        "sketch.pattern_circular",
        json!({"sketch": sk, "entities": [c], "count": 4, "center": [5, 5], "total_angle_deg": 90}),
    );
    let new = ids(&made, "entities");
    let i = info(&r, &mut s, sk);
    let last = xy(&entity(&i, *new.last().unwrap())["center"]);
    assert!(near(last[0], 5.0) && near(last[1], 15.0), "{last:?}");
    let first = xy(&entity(&i, new[0])["center"]);
    assert!(near(first[0], 5.0 + 10.0 * 30f64.to_radians().cos()) && near(first[1], 5.0 + 5.0));
    // negative: clockwise
    let made = call(
        &r,
        &mut s,
        "sketch.pattern_circular",
        json!({"sketch": sk, "entities": [c], "count": 2, "center": [5, 5], "total_angle_deg": -90}),
    );
    let i = info(&r, &mut s, sk);
    let d = xy(&entity(&i, ids(&made, "entities")[0])["center"]);
    assert!(near(d[0], 5.0) && near(d[1], -5.0), "{d:?}");
}

#[test]
fn patterns_are_refused_when_they_make_no_sense() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [10.0, 0.0], 1.0);
    let lin = |s: &mut Session, args: Value| refused(&r, s, "sketch.pattern_linear", args);
    assert!(
        lin(
            &mut s,
            json!({"sketch": sk, "entities": [c], "count": 1, "spacing": [5, 0]})
        )
        .contains("count")
    );
    assert!(
        lin(
            &mut s,
            json!({"sketch": sk, "entities": [c], "count": 3, "spacing": [0, 0]})
        )
        .contains("zero")
    );
    assert!(lin(&mut s, json!({"sketch": sk, "entities": [c], "count": 3})).contains("spacing"));
    assert!(
        lin(
            &mut s,
            json!({"sketch": sk, "entities": [c], "count": 3, "spacing": [1, 0], "distance": 4})
        )
        .contains("spacing")
    );
    assert!(
        lin(
            &mut s,
            json!({"sketch": sk, "entities": [c], "count": 3, "direction": [0, 0], "distance": 4})
        )
        .contains("direction")
    );
    assert!(
        lin(
            &mut s,
            json!({"sketch": sk, "entities": [], "count": 3, "spacing": [1, 0]})
        )
        .contains("at least one")
    );
    assert!(
        lin(
            &mut s,
            json!({"sketch": sk, "entities": [c], "count": 5000, "spacing": [1, 0]})
        )
        .contains("count")
    );
    let circ = |s: &mut Session, args: Value| refused(&r, s, "sketch.pattern_circular", args);
    assert!(
        circ(
            &mut s,
            json!({"sketch": sk, "entities": [c], "count": 1, "center": [0, 0]})
        )
        .contains("count")
    );
    assert!(circ(&mut s, json!({"sketch": sk, "entities": [c], "count": 4, "center": [0, 0], "total_angle_deg": 0})).contains("non-zero"));
    assert!(
        circ(
            &mut s,
            json!({"sketch": sk, "entities": [999], "count": 4, "center": [0, 0]})
        )
        .contains("999")
    );
    assert_eq!(
        info(&r, &mut s, sk)["entities"].as_array().unwrap().len(),
        1,
        "nothing was left behind"
    );
}

// ================================================ move, copy, rotate, scale

#[test]
fn move_shifts_what_is_chosen_and_the_constraints_still_hold() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [10.0, 10.0], [30.0, 20.0]);
    call(
        &r,
        &mut s,
        "sketch.move",
        json!({"sketch": sk, "entities": lines, "delta": [3, -2]}),
    );
    let i = info(&r, &mut s, sk);
    assert_eq!(xy(&entity(&i, lines[0])["from"]), [13.0, 8.0]);
    assert_eq!(xy(&entity(&i, lines[2])["from"]), [33.0, 18.0]);
    assert!(has_area(&regions(&r, &mut s, sk), 200.0));
    // one side only: it drags the others, which stay upright by their constraints
    call(
        &r,
        &mut s,
        "sketch.move",
        json!({"sketch": sk, "entities": [lines[0]], "delta": [0, 5]}),
    );
    let i = info(&r, &mut s, sk);
    assert!(
        has_area(&regions(&r, &mut s, sk), 20.0 * 5.0),
        "the box is now 5 high"
    );
    let right = entity(&i, lines[1]);
    assert!(
        near(xy(&right["from"])[0], xy(&right["to"])[0]),
        "still vertical"
    );
}

#[test]
fn move_refuses_a_fixed_point_and_a_zero_move() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [5.0, 5.0], 2.0);
    let centre = entity(&info(&r, &mut s, sk), c)["points"][0]
        .as_u64()
        .unwrap();
    call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "fix", "points": [centre]}),
    );
    let m = refused(
        &r,
        &mut s,
        "sketch.move",
        json!({"sketch": sk, "entities": [c], "delta": [1, 0]}),
    );
    assert!(m.contains(&format!("Point {centre} is fixed")), "{m}");
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.move",
            json!({"sketch": sk, "entities": [c], "delta": [0, 0]})
        )
        .contains("zero")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.move",
            json!({"sketch": sk, "entities": [], "delta": [1, 0]})
        )
        .contains("at least one")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.move",
            json!({"sketch": sk, "entities": [77], "delta": [1, 0]})
        )
        .contains("77")
    );
    assert_eq!(xy(&entity(&info(&r, &mut s, sk), c)["center"]), [5.0, 5.0]);
}

#[test]
fn copy_makes_new_geometry_and_joins_it_where_it_touches() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [0.0, 0.0], [20.0, 10.0]);
    let made = call(
        &r,
        &mut s,
        "sketch.copy",
        json!({"sketch": sk, "entities": lines, "delta": [0, 15]}),
    );
    assert_eq!(ids(&made, "entities").len(), 4);
    let i = info(&r, &mut s, sk);
    assert_eq!(
        xy(&entity(&i, ids(&made, "entities")[0])["from"]),
        [0.0, 15.0]
    );
    assert_eq!(i["entities"].as_array().unwrap().len(), 8);
    // two separate rectangles of 200
    let areas = regions(&r, &mut s, sk);
    assert_eq!(
        areas.iter().filter(|a| (**a - 200.0).abs() < 1e-6).count(),
        2,
        "{areas:?}"
    );
    // a copy that lands on a point is joined to it: the second circle's centre is the first's end
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l = add_line(&r, &mut s, sk, [0.0, 0.0], [10.0, 0.0]);
    let made = call(
        &r,
        &mut s,
        "sketch.copy",
        json!({"sketch": sk, "entities": [l], "delta": [10, 0]}),
    );
    let i = info(&r, &mut s, sk);
    let (a, b) = (entity(&i, l), entity(&i, ids(&made, "entities")[0]));
    assert_eq!(a["points"][1], b["points"][0], "end to end");
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.copy",
            json!({"sketch": sk, "entities": [l], "delta": [0, 0]})
        )
        .contains("zero")
    );
}

#[test]
fn rotate_turns_in_place_or_makes_a_turned_copy() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l = add_line(&r, &mut s, sk, [10.0, 0.0], [20.0, 0.0]);
    let arc = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_arc",
            json!({"sketch": sk, "center": [30, 0], "radius": 3, "start_deg": 10, "end_deg": 100}),
        ),
        "entities",
    )[0];
    call(
        &r,
        &mut s,
        "sketch.rotate",
        json!({"sketch": sk, "entities": [l, arc], "angle_deg": 90, "about": [0, 0]}),
    );
    let i = info(&r, &mut s, sk);
    let d = entity(&i, l);
    assert!(near(xy(&d["from"])[0], 0.0) && near(xy(&d["from"])[1], 10.0));
    assert!(near(xy(&d["to"])[0], 0.0) && near(xy(&d["to"])[1], 20.0));
    let a = entity(&i, arc);
    assert!(near(xy(&a["center"])[0], 0.0) && near(xy(&a["center"])[1], 30.0));
    assert!(
        near(num(&a["start_deg"]), 100.0) && near(num(&a["end_deg"]), 190.0),
        "{a}"
    );
    // a copy about a point on the line: 45 degrees about its start
    let made = call(
        &r,
        &mut s,
        "sketch.rotate",
        json!({"sketch": sk, "entities": [l], "angle_deg": 45, "about": [0, 10], "copy": true}),
    );
    let i = info(&r, &mut s, sk);
    let c = entity(&i, ids(&made, "entities")[0]);
    let len = 10.0;
    assert!(
        near(xy(&c["to"])[0], -len * 45f64.to_radians().sin())
            && near(xy(&c["to"])[1], 10.0 + len * 45f64.to_radians().cos()),
        "{c}"
    );
    assert_eq!(
        c["points"][0], d["points"][0],
        "the start is on the pivot, so shared"
    );
    assert!(near(length(&i, l), 10.0), "the original is as it was");
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.rotate",
            json!({"sketch": sk, "entities": [l], "angle_deg": 360, "about": [0, 0]})
        )
        .contains("turns")
    );
}

#[test]
fn scale_changes_size_about_a_point_and_radii_follow() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let c = add_circle(&r, &mut s, sk, [4.0, 2.0], 2.0);
    let e = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_ellipse",
            json!({"sketch": sk, "center": [40, 0], "major_radius": 6, "minor_radius": 2}),
        ),
        "entities",
    )[0];
    call(
        &r,
        &mut s,
        "sketch.scale",
        json!({"sketch": sk, "entities": [c, e], "factor": 3, "about": [0, 0]}),
    );
    let i = info(&r, &mut s, sk);
    let d = entity(&i, c);
    assert_eq!(xy(&d["center"]), [12.0, 6.0]);
    assert!(near(num(&d["radius"]), 6.0));
    let d = entity(&i, e);
    assert!(near(num(&d["major_radius"]), 18.0) && near(num(&d["minor_radius"]), 6.0));
    assert_eq!(xy(&d["center"]), [120.0, 0.0]);
    // a copy of a rectangle at factor 2 about (0,0) has four times the area
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [10.0, 10.0], [20.0, 15.0]);
    call(
        &r,
        &mut s,
        "sketch.scale",
        json!({"sketch": sk, "entities": lines, "factor": 2, "about": [0, 0], "copy": true}),
    );
    let areas = regions(&r, &mut s, sk);
    assert!(
        has_area(&areas, 50.0) && has_area(&areas, 200.0),
        "{areas:?}"
    );
    for (f, why) in [(0.0, "positive"), (-2.0, "positive"), (1.0, "nothing")] {
        let m = refused(
            &r,
            &mut s,
            "sketch.scale",
            json!({"sketch": sk, "entities": lines, "factor": f, "about": [0, 0]}),
        );
        assert!(m.contains(why), "{m}");
    }
}

// ================================================================ fillet, chamfer

/// A right triangle with its corner at (10, 10) and 20-long legs.
fn triangle(r: &CommandRegistry, s: &mut Session, sk: i64) -> Vec<u64> {
    ids(
        &call(
            r,
            s,
            "sketch.add_polyline",
            json!({"sketch": sk, "points": [[30, 10], [10, 10], [10, 30]], "closed": true}),
        ),
        "entities",
    )
}

#[test]
fn a_right_angle_corner_rounded_with_radius_5_has_tangent_points_5_from_the_corner() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let tri = triangle(&r, &mut s, sk);
    let made = call(
        &r,
        &mut s,
        "sketch.fillet",
        json!({"sketch": sk, "corner": [10.5, 10.5], "radius": 5}),
    );
    let arc = ids(&made, "entities")[0];
    assert_eq!(ids(&made, "constraints").len(), 2, "tangent to both lines");
    let i = info(&r, &mut s, sk);
    let a = entity(&i, arc);
    assert_eq!(a["kind"], json!("arc"));
    assert!(near(num(&a["radius"]), 5.0));
    // centre 5 in from both legs
    assert!(
        near(xy(&a["center"])[0], 15.0) && near(xy(&a["center"])[1], 15.0),
        "{a}"
    );
    // the legs end 5 from the corner
    let (l1, l2) = (entity(&i, tri[0]), entity(&i, tri[1]));
    assert!(
        near(xy(&l1["to"])[0], 15.0) && near(xy(&l1["to"])[1], 10.0),
        "{l1}"
    );
    assert!(
        near(xy(&l2["from"])[0], 10.0) && near(xy(&l2["from"])[1], 15.0),
        "{l2}"
    );
    assert!(near(length(&i, tri[0]), 15.0) && near(length(&i, tri[1]), 15.0));
    // the arc quarter is the short one, and the profile is the triangle less the corner
    assert!(near(num(&a["end_deg"]) - num(&a["start_deg"]), 90.0), "{a}");
    let want = 200.0 - (25.0 - PI * 25.0 / 4.0);
    assert!(
        has_area(&regions(&r, &mut s, sk), want),
        "{:?}",
        regions(&r, &mut s, sk)
    );
    extrude(&r, &mut s, sk, 4.0);
    assert!(near(volume(&r, &mut s), want * 4.0));
    // the corner point is gone with nothing left over: origin, two far ends, two tangent points, the centre
    assert_eq!(i["points"].as_array().unwrap().len(), 6, "{}", i["points"]);
    assert!(
        !i["points"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["at"] == json!([10.0, 10.0])),
        "no point at the old corner"
    );
}

#[test]
fn a_fillet_between_lines_at_60_degrees_is_tangent_to_both() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    // corner at (10, 10); legs along +x and at 60 degrees, 20 long
    let p1 = [30.0, 10.0];
    let p2 = [
        10.0 + 20.0 * 60f64.to_radians().cos(),
        10.0 + 20.0 * 60f64.to_radians().sin(),
    ];
    let ls = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_polyline",
            json!({"sketch": sk, "points": [p1, [10, 10], p2]}),
        ),
        "entities",
    );
    let made = call(
        &r,
        &mut s,
        "sketch.fillet",
        json!({"sketch": sk, "entities": [ls[0], ls[1]], "radius": 3, "dimension": true}),
    );
    let arc = ids(&made, "entities")[0];
    let i = info(&r, &mut s, sk);
    let a = entity(&i, arc);
    let c = xy(&a["center"]);
    // tangent length r / tan(30 degrees) along each leg
    let t = 3.0 / 30f64.to_radians().tan();
    let l1 = entity(&i, ls[0]);
    assert!(
        near(xy(&l1["to"])[0], 10.0 + t) && near(xy(&l1["to"])[1], 10.0),
        "{l1}"
    );
    // the centre is 3 above the first leg and 3 from the second line
    assert!(near(c[1], 13.0), "{c:?}");
    let d =
        ((c[0] - 10.0) * 60f64.to_radians().sin() - (c[1] - 10.0) * 60f64.to_radians().cos()).abs();
    assert!(near(d, 3.0), "{d}");
    assert!(
        i["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k["kind"] == "radius" && near(num(&k["value"]), 3.0))
    );
    assert_eq!(made["status"]["solved"], json!(true));
}

#[test]
fn a_fillet_that_is_too_large_or_has_no_corner_is_refused() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let tri = triangle(&r, &mut s, sk);
    // the tangent length of a right angle equals the radius: it must be under 20
    for rad in [20.0, 25.0] {
        let m = refused(
            &r,
            &mut s,
            "sketch.fillet",
            json!({"sketch": sk, "corner": [10, 10], "radius": rad}),
        );
        assert!(
            m.contains("only 20.0000 long") && m.contains("radius"),
            "{m}"
        );
    }
    call(
        &r,
        &mut s,
        "sketch.fillet",
        json!({"sketch": sk, "corner": [10, 10], "radius": 19.0}),
    );
    // lines that share no point, two lines of one straight line, the wrong kind of entity
    let a = add_line(&r, &mut s, sk, [100.0, 0.0], [110.0, 0.0]);
    let b = add_line(&r, &mut s, sk, [120.0, 0.0], [130.0, 0.0]);
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.fillet",
            json!({"sketch": sk, "entities": [a, b], "radius": 1})
        )
        .contains("share no end point")
    );
    let c = add_line(&r, &mut s, sk, [110.0, 0.0], [120.0, 0.0]);
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.fillet",
            json!({"sketch": sk, "entities": [a, c], "radius": 1})
        )
        .contains("one straight line")
    );
    let circ = add_circle(&r, &mut s, sk, [200.0, 0.0], 2.0);
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.fillet",
            json!({"sketch": sk, "entities": [a, circ], "radius": 1})
        )
        .contains("not a line")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.fillet",
            json!({"sketch": sk, "radius": 1})
        )
        .contains("Say which corner")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.fillet",
            json!({"sketch": sk, "corner": [1, 1], "entities": [a, c], "radius": 1})
        )
        .contains("not both")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.fillet",
            json!({"sketch": sk, "entities": [a], "radius": 1})
        )
        .contains("2 ids")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.fillet",
            json!({"sketch": sk, "corner": [1, 1], "radius": 0})
        )
        .contains("positive")
    );
    let _ = tri;
}

#[test]
fn a_fillet_says_which_constraints_went_with_the_old_corner() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let lines = rect(&r, &mut s, sk, [10.0, 10.0], [30.0, 20.0]);
    // the corner point (10, 10) is where the left line ends and the bottom line begins
    let i = info(&r, &mut s, sk);
    let corner = entity(&i, lines[0])["points"][0].as_u64().unwrap();
    let other = entity(&i, lines[0])["points"][1].as_u64().unwrap();
    let dim = call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": [corner, other], "value": 20}),
    );
    let made = call(
        &r,
        &mut s,
        "sketch.fillet",
        json!({"sketch": sk, "corner": [10, 10], "radius": 2}),
    );
    assert!(
        ids(&made, "dropped_constraints").contains(&dim["constraint"].as_u64().unwrap()),
        "{made}"
    );
    let i = info(&r, &mut s, sk);
    // level and upright are kept: the legs keep their direction
    let kinds = constraint_kinds(&i);
    assert_eq!(kinds.iter().filter(|k| *k == "horizontal").count(), 2);
    assert_eq!(kinds.iter().filter(|k| *k == "vertical").count(), 2);
    assert_eq!(kinds.iter().filter(|k| *k == "tangent").count(), 2);
    // the rectangle less one rounded corner: 200 - r^2 (1 - pi/4)
    assert!(has_area(
        &regions(&r, &mut s, sk),
        200.0 - 4.0 * (1.0 - PI / 4.0)
    ));
}

#[test]
fn a_chamfer_cuts_the_corner_with_a_straight_line() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let tri = triangle(&r, &mut s, sk);
    let made = call(
        &r,
        &mut s,
        "sketch.chamfer",
        json!({"sketch": sk, "corner": [10, 10], "distance": 4}),
    );
    let cut = ids(&made, "entities")[0];
    let i = info(&r, &mut s, sk);
    assert!(near(length(&i, cut), 4.0 * 2f64.sqrt()));
    assert!(near(length(&i, tri[0]), 16.0) && near(length(&i, tri[1]), 16.0));
    // 200 less the cut-off triangle of legs 4 and 4
    let want = 200.0 - 8.0;
    assert!(has_area(&regions(&r, &mut s, sk), want));
    extrude(&r, &mut s, sk, 2.0);
    assert!(near(volume(&r, &mut s), want * 2.0));
    // two distances
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let tri = triangle(&r, &mut s, sk);
    call(
        &r,
        &mut s,
        "sketch.chamfer",
        json!({"sketch": sk, "entities": [tri[0], tri[1]], "distance": 3, "distance2": 5}),
    );
    let i = info(&r, &mut s, sk);
    // the first named line is cut 3 from the corner, the second 5
    assert!(
        near(length(&i, tri[0]), 17.0) && near(length(&i, tri[1]), 15.0),
        "{i}"
    );
    assert!(has_area(&regions(&r, &mut s, sk), 200.0 - 7.5));
}

#[test]
fn a_chamfer_longer_than_a_line_is_refused() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    triangle(&r, &mut s, sk);
    for d in [20.0, 30.0] {
        let m = refused(
            &r,
            &mut s,
            "sketch.chamfer",
            json!({"sketch": sk, "corner": [10, 10], "distance": d}),
        );
        assert!(m.contains("as long as"), "{m}");
    }
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.chamfer",
            json!({"sketch": sk, "corner": [10, 10], "distance": 0})
        )
        .contains("positive")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.chamfer",
            json!({"sketch": sk, "corner": [10, 10], "distance": 2, "distance2": -1})
        )
        .contains("positive")
    );
    assert!(
        refused(
            &r,
            &mut s,
            "sketch.chamfer",
            json!({"sketch": sk, "distance": 2})
        )
        .contains("Say which corner")
    );
    assert_eq!(
        info(&r, &mut s, sk)["entities"].as_array().unwrap().len(),
        3
    );
}

// ============================================================ dimensions

#[test]
fn angle_radius_and_distance_dimensions_work_on_the_new_geometry() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let tri = triangle(&r, &mut s, sk);
    let made = call(
        &r,
        &mut s,
        "sketch.fillet",
        json!({"sketch": sk, "corner": [10, 10], "radius": 3}),
    );
    let arc = ids(&made, "entities")[0];
    // a radius dimension on the fillet and an angle between the two legs: the fillet's own legs are tangent
    call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius", "entities": [arc], "value": 6}),
    );
    let i = info(&r, &mut s, sk);
    assert!(near(num(&entity(&i, arc)["radius"]), 6.0));
    let ang = call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "angle", "entities": [tri[2], tri[0]], "value": 45}),
    );
    assert_eq!(ang["status"]["solved"], json!(true), "{ang}");
    // the second line is turned 45 degrees from the first, counter-clockwise (mod 360)
    let i = info(&r, &mut s, sk);
    let dir = |id: u64| {
        let e = entity(&i, id);
        let (f, t) = (xy(&e["from"]), xy(&e["to"]));
        (t[1] - f[1]).atan2(t[0] - f[0]).to_degrees()
    };
    assert!(
        near((dir(tri[0]) - dir(tri[2])).rem_euclid(360.0), 45.0),
        "{i}"
    );
}

// ============================================================ save and open

#[test]
fn a_sketch_with_every_new_kind_survives_save_and_open() {
    let d = std::env::temp_dir().join(format!("sf-sketch-edit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (r, mut s) = setup();
    s.project_dir = Some(d);
    let sk = new_sketch(&r, &mut s);
    let e = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_ellipse",
            json!({"sketch": sk, "center": [3, 2], "major_radius": 10, "minor_radius": 6, "rotation_deg": 30}),
        ),
        "entities",
    )[0];
    call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius_major", "entities": [e], "value": 11}),
    );
    call(
        &r,
        &mut s,
        "sketch.add_elliptic_arc",
        json!({"sketch": sk, "center": [60, 0], "major_radius": 10, "minor_radius": 4, "start_deg": 0, "end_deg": 180}),
    );
    let tri_origin = 100.0;
    let ls = ids(
        &call(
            &r,
            &mut s,
            "sketch.add_polyline",
            json!({"sketch": sk, "points": [[tri_origin + 30.0, 10], [tri_origin + 10.0, 10], [tri_origin + 10.0, 30]], "closed": true}),
        ),
        "entities",
    );
    call(
        &r,
        &mut s,
        "sketch.fillet",
        json!({"sketch": sk, "entities": [ls[0], ls[1]], "radius": 4}),
    );
    call(
        &r,
        &mut s,
        "sketch.offset",
        json!({"sketch": sk, "entities": [ls[2]], "distance": 1, "toward": [0, 0]}),
    );
    let before = info(&r, &mut s, sk);
    call(&r, &mut s, "document.save", json!({"path": "edit"}));
    let opened = call(&r, &mut s, "document.open", json!({"path": "edit.sforge"}));
    let doc = opened["doc"].as_str().unwrap().to_owned();
    let after = call(&r, &mut s, "sketch.info", json!({"doc": doc, "sketch": sk}));
    assert_eq!(after["entities"], before["entities"]);
    assert_eq!(after["constraints"], before["constraints"]);
    assert_eq!(after["status"], before["status"]);
    assert_eq!(of_kind(&after, "ellipse").len(), 1);
    assert_eq!(of_kind(&after, "elliptic_arc").len(), 1);
    assert_eq!(of_kind(&after, "arc").len(), 1);
    let areas = call(
        &r,
        &mut s,
        "part.regions",
        json!({"doc": doc, "sketch": sk}),
    );
    assert!(
        areas["regions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| (num(&x["area"]) - PI * 11.0 * 6.0).abs() < 1e-3),
        "{areas}"
    );
}

// ================================================================ undo

#[test]
fn every_edit_is_one_undo_step() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let tri = triangle(&r, &mut s, sk);
    let before = info(&r, &mut s, sk);
    call(
        &r,
        &mut s,
        "sketch.fillet",
        json!({"sketch": sk, "corner": [10, 10], "radius": 3}),
    );
    call(
        &r,
        &mut s,
        "sketch.mirror",
        json!({"sketch": sk, "entities": tri, "axis_line": "y"}),
    );
    call(&r, &mut s, "session.undo", json!({}));
    call(&r, &mut s, "session.undo", json!({}));
    let after = info(&r, &mut s, sk);
    assert_eq!(after["entities"], before["entities"]);
    assert_eq!(after["points"], before["points"]);
    assert_eq!(after["constraints"], before["constraints"]);
}
