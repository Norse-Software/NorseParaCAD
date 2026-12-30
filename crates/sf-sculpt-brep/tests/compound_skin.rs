#![allow(clippy::unwrap_used, clippy::expect_used)]
//! One outer skin over bodies that poke into each other (a figure built from a body, wings and a
//! beak that are anchored a few millimetres inside it): the skin must be one closed surface over
//! the union, with no inner walls and no material of a part left inside another, and a remesh
//! must keep it so. Every expectation is worked out here: the volumes of the unions in closed
//! form, the inside tests of boxes, spheres and cylinders, and triangle crossings by the oracle
//! in `sf-sculpt/tests/oracle` (a separating-axis test, not the engine's).

mod common;
#[path = "../../sf-sculpt/tests/oracle/mod.rs"]
mod oracle;

use common::rig::Rig;
use oracle::{V3, closed_and_oriented, crossing_pairs, volume};
use serde_json::{Value, json};
use std::f64::consts::PI;

struct Mesh {
    points: Vec<V3>,
    tris: Vec<[usize; 3]>,
}

fn mesh(rig: &mut Rig) -> Mesh {
    let m = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    Mesh {
        points: serde_json::from_value(m["points"].clone()).unwrap(),
        tris: serde_json::from_value(m["triangle_indices"].clone()).unwrap(),
    }
}

fn primitive(rig: &mut Rig, args: Value) -> Value {
    let r = rig.ok("feature.add_primitive", args);
    assert_eq!(r["built"], json!(true), "{r}");
    r
}

fn covers(r: &Value) -> Vec<String> {
    let mut c: Vec<String> = serde_json::from_value(r["covers"].clone()).unwrap_or_default();
    c.sort();
    c
}

/// What every skin over the union must be: one closed oriented surface without crossings,
/// enclosing `expected` (within `rel`), with no vertex strictly inside any of the parts
/// (`inside` gives how deep a point is inside a part, positive inside).
fn assert_one_skin(m: &Mesh, expected: f64, rel: f64, inside: &dyn Fn(V3) -> f64) {
    assert!(closed_and_oriented(&m.tris), "the skin is not closed");
    let v = volume(&m.points, &m.tris);
    assert!(
        (v - expected).abs() <= rel * expected,
        "volume {v}, the union is {expected}"
    );
    assert_eq!(crossing_pairs(&m.points, &m.tris), 0, "triangles cross");
    let deepest = m.points.iter().map(|&p| inside(p)).fold(f64::MIN, f64::max);
    assert!(deepest < 1e-6, "a vertex lies {deepest} mm inside a part");
}

/// How deep `p` is inside the box from `lo` to `hi` (negative outside).
fn in_box(p: V3, lo: V3, hi: V3) -> f64 {
    (0..3)
        .map(|k| (p[k] - lo[k]).min(hi[k] - p[k]))
        .fold(f64::MAX, f64::min)
}

fn in_sphere(p: V3, c: V3, r: f64) -> f64 {
    r - ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt()
}

/// A cylinder of radius `r` on the z axis through (x, y), from `z0` to `z1`.
fn in_cylinder(p: V3, x: f64, y: f64, r: f64, z0: f64, z1: f64) -> f64 {
    let radial = r - ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt();
    radial.min(p[2] - z0).min(z1 - p[2])
}

// ------------------------------------------------------------------ boxes (exact)

/// A body 100 x 100 x 100 and a wing 80 x 20 x 10 that pokes 40 into it from the side.
fn body_and_wing(operation: &str) -> Rig {
    let mut rig = Rig::empty();
    rig.add_box(100.0, 100.0, 100.0, [0.0, 0.0, 0.0]);
    primitive(
        &mut rig,
        json!({"kind": "box", "a": 80, "b": 20, "c": 10, "origin": [60, 40, 45], "operation": operation}),
    );
    rig
}

const WING_UNION: f64 = 1e6 + 80.0 * 20.0 * 10.0 - 40.0 * 20.0 * 10.0;

fn inside_body_or_wing(p: V3) -> f64 {
    in_box(p, [0.0; 3], [100.0; 3]).max(in_box(p, [60.0, 40.0, 45.0], [140.0, 60.0, 55.0]))
}

#[test]
fn a_wing_made_as_a_new_body_that_pokes_into_the_body_is_under_one_skin() {
    let mut rig = body_and_wing("new");
    let r = rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": 28}),
    );
    assert_eq!(covers(&r), ["Solid1", "Solid2"], "{r}");
    assert!(r.get("not_fused").is_none());
    let m = mesh(&mut rig);
    // flat faces: the skin lies on them, the volume is exact
    assert_one_skin(&m, WING_UNION, 1e-9, &inside_body_or_wing);
    // the part of the wing inside the body is gone: no vertex on its hidden faces
    let hidden = m
        .points
        .iter()
        .filter(|p| p[0] < 100.0 - 1e-6 && p[0] > 60.0 + 1e-6)
        .filter(|p| (p[1] - 40.0).abs() < 1e-9 || (p[1] - 60.0).abs() < 1e-9)
        .count();
    assert_eq!(hidden, 0, "vertices on the wing's walls inside the body");
}

#[test]
fn either_body_names_the_same_skin_and_a_joined_wing_is_the_same_shape() {
    let mut rig = body_and_wing("new");
    let a = rig.ok(
        "sculpt.create",
        json!({"name": "one", "frame": {"kind": "body", "body": "Solid2"}, "resolution": 28}),
    );
    assert_eq!(covers(&a), ["Solid1", "Solid2"]);
    // with no body named: both are one skin, so there is nothing to choose
    let b = rig.ok(
        "sculpt.create",
        json!({"name": "two", "frame": {"kind": "body"}, "resolution": 28}),
    );
    assert_eq!(covers(&b), ["Solid1", "Solid2"]);
    let mut joined = body_and_wing("join");
    let j = joined.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 28}),
    );
    assert_eq!(covers(&j), ["Solid1"]);
    assert_one_skin(&mesh(&mut joined), WING_UNION, 1e-9, &inside_body_or_wing);
}

#[test]
fn two_wings_and_a_beak_are_one_skin_with_the_body() {
    let mut rig = body_and_wing("new");
    // the other wing, and a beak 30 x 30 x 30 sunk 10 into the front
    primitive(
        &mut rig,
        json!({"kind": "box", "a": 80, "b": 20, "c": 10, "origin": [-40, 40, 45], "operation": "new"}),
    );
    primitive(
        &mut rig,
        json!({"kind": "box", "a": 30, "b": 30, "c": 30, "origin": [35, -20, 35], "operation": "new"}),
    );
    let r = rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body", "body": "Solid3"}, "resolution": 30}),
    );
    assert_eq!(covers(&r), ["Solid1", "Solid2", "Solid3", "Solid4"], "{r}");
    let expected = WING_UNION + 40.0 * 20.0 * 10.0 + 30.0 * 20.0 * 30.0;
    let inside = |p: V3| {
        inside_body_or_wing(p)
            .max(in_box(p, [-40.0, 40.0, 45.0], [40.0, 60.0, 55.0]))
            .max(in_box(p, [35.0, -20.0, 35.0], [65.0, 10.0, 65.0]))
    };
    assert_one_skin(&mesh(&mut rig), expected, 1e-9, &inside);
}

#[test]
fn a_body_far_from_the_others_keeps_a_skin_of_its_own() {
    let mut rig = body_and_wing("new");
    rig.add_box(10.0, 10.0, 10.0, [300.0, 0.0, 0.0]);
    let r = rig.ok(
        "sculpt.create",
        json!({"name": "far", "frame": {"kind": "body", "body": "Solid3"}, "resolution": 4}),
    );
    assert_eq!(covers(&r), ["Solid3"]);
    let near = rig.ok(
        "sculpt.create",
        json!({"name": "near", "frame": {"kind": "body", "body": "Solid1"}, "resolution": 28}),
    );
    assert_eq!(covers(&near), ["Solid1", "Solid2"]);
}

// ------------------------------------------------------------------ curved parts

#[test]
fn two_overlapping_balls_are_one_skin_with_the_volume_of_their_union() {
    let (r, d) = (40.0f64, 40.0f64);
    let mut rig = Rig::empty();
    primitive(
        &mut rig,
        json!({"kind": "sphere", "a": r, "origin": [0, 0, 0], "operation": "new"}),
    );
    primitive(
        &mut rig,
        json!({"kind": "sphere", "a": r, "origin": [d, 0, 0], "operation": "new"}),
    );
    let res = rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": 32}),
    );
    assert_eq!(covers(&res), ["Solid1", "Solid2"]);
    // two balls of radius r, centres d apart, share a lens of pi (4r + d)(2r - d)^2 / 12
    let ball = 4.0 / 3.0 * PI * r.powi(3);
    let lens = PI * (4.0 * r + d) * (2.0 * r - d).powi(2) / 12.0;
    let union = 2.0 * ball - lens;
    let inside = |p: V3| in_sphere(p, [0.0; 3], r).max(in_sphere(p, [d, 0.0, 0.0], r));
    // the chords of the skin cut a little off the round faces
    assert_one_skin(&mesh(&mut rig), union, 0.01, &inside);
    // the two balls kept apart would be 18 % more
    assert!(lens / union > 0.15);
}

#[test]
fn a_rod_from_the_middle_of_a_ball_out_through_its_top_is_one_skin() {
    let (big, a, h) = (40.0f64, 10.0f64, 60.0);
    let mut rig = Rig::empty();
    primitive(
        &mut rig,
        json!({"kind": "sphere", "a": big, "origin": [0, 0, 0], "operation": "new"}),
    );
    primitive(
        &mut rig,
        json!({"kind": "cylinder", "a": a, "b": h, "origin": [0, 0, 0], "operation": "new"}),
    );
    let res = rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body", "body": "Solid2"}, "resolution": 32}),
    );
    assert_eq!(covers(&res), ["Solid1", "Solid2"]);
    // the part of the rod inside the ball: half of a cylinder through a ball,
    // (2 pi / 3) (R^3 - (R^2 - a^2)^(3/2))
    let ball = 4.0 / 3.0 * PI * big.powi(3);
    let rod = PI * a * a * h;
    let shared = 2.0 * PI / 3.0 * (big.powi(3) - (big * big - a * a).powf(1.5));
    let union = ball + rod - shared;
    let inside = |p: V3| in_sphere(p, [0.0; 3], big).max(in_cylinder(p, 0.0, 0.0, a, 0.0, h));
    assert_one_skin(&mesh(&mut rig), union, 0.01, &inside);
    // the shared part is more than the tolerance: a skin that kept it would fail
    assert!(shared / union > 0.04);
}

// ------------------------------------------------------------------ remesh and moved parts

#[test]
fn a_remesh_of_the_skin_over_overlapping_parts_keeps_one_skin() {
    let mut rig = body_and_wing("new");
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": 14}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "dents"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [50, 50, 100], "radius": 20, "depth": 4}),
    );
    let coarse = mesh(&mut rig);
    let r = rig.ok("sculpt.remesh", json!({"resolution": 28}));
    assert_eq!(covers(&r), ["Solid1", "Solid2"], "{r}");
    let fine = mesh(&mut rig);
    assert!(fine.tris.len() > 2 * coarse.tris.len());
    assert!(closed_and_oriented(&fine.tris));
    assert_eq!(crossing_pairs(&fine.points, &fine.tris), 0);
    // the bump on the top was carried over, and nothing of the wing is inside the body
    let top = fine.points.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    assert!((top - 104.0).abs() < 0.5, "the bump reaches {top}");
    let off_bump = |p: V3| p[2] < 99.0;
    let deepest = fine
        .points
        .iter()
        .filter(|p| off_bump(**p))
        .map(|&p| inside_body_or_wing(p))
        .fold(f64::MIN, f64::max);
    assert!(deepest < 1e-6, "a vertex is {deepest} inside");
    let v = volume(&fine.points, &fine.tris);
    assert!(v > WING_UNION && v < WING_UNION + 20.0 * 20.0 * 4.0 * PI);
}

#[test]
fn a_wing_moved_into_the_sculpted_body_afterwards_joins_the_skin() {
    let mut rig = Rig::empty();
    rig.add_box(100.0, 100.0, 100.0, [0.0, 0.0, 0.0]);
    // the wing first stands clear of the body
    let w = primitive(
        &mut rig,
        json!({"kind": "box", "a": 80, "b": 20, "c": 10, "origin": [160, 40, 45], "operation": "new"}),
    );
    let r = rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": 28}),
    );
    assert_eq!(covers(&r), ["Solid1"]);
    rig.ok("sculpt.layer_add", json!({"name": "dents"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [0, 50, 50], "radius": 15, "depth": 3}),
    );
    // then it is moved so that it pokes 40 into the body
    let feature = w.get("id").or_else(|| w.get("feature")).cloned().unwrap();
    rig.ok(
        "feature.update",
        json!({"feature": feature, "set": {"origin": [60, 40, 45]}}),
    );
    let listed = rig.ok("sculpt.list", json!({}));
    assert_eq!(
        covers(&listed["sculpts"][0]),
        ["Solid1", "Solid2"],
        "{listed}"
    );
    let m = mesh(&mut rig);
    assert!(closed_and_oriented(&m.tris));
    assert_eq!(crossing_pairs(&m.points, &m.tris), 0);
    // the sculpt on the far side stayed, and nothing of the wing is inside the body
    let left = m.points.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
    assert!((left + 3.0).abs() < 0.3, "the bump on the far side: {left}");
    let deepest = m
        .points
        .iter()
        .filter(|p| p[0] > 1.0)
        .map(|&p| inside_body_or_wing(p))
        .fold(f64::MIN, f64::max);
    assert!(deepest < 1e-6, "a vertex is {deepest} inside");
    let right = m.points.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
    assert!(
        (right - 140.0).abs() < 1e-6,
        "the skin reaches the wing tip: {right}"
    );
}

#[test]
fn finer_skins_over_the_body_and_wing_do_not_fold_over_themselves() {
    // a face with a hole (the side of the body where the wing goes in) refined to a fine skin:
    // the middles of its edges are put on the face exactly
    for res in [40u32, 56] {
        let mut rig = body_and_wing("new");
        rig.ok(
            "sculpt.create",
            json!({"name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": res}),
        );
        assert_one_skin(&mesh(&mut rig), WING_UNION, 1e-9, &inside_body_or_wing);
    }
}
