#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A sculpt on a body when a feature is added to the body that changes its faces (a cylinder
//! joined to a box, a hole cut through): the skin must stay one clean surface over the new body,
//! the sculpt on the faces that did not change must stay where it was, and a skin must not be
//! pulled across the body like an accordion. (BUG-01.)

mod common;

use common::rig::Rig;
use serde_json::{Value, json};

type V3 = [f64; 3];

const SIDE: f64 = 200.0;
/// The cells along the longest side the skin is made with: an edge of 10 mm.
const CELLS: u32 = 20;
const EDGE: f64 = SIDE / CELLS as f64;

struct Mesh {
    points: Vec<V3>,
    tris: Vec<[usize; 3]>,
    volume: f64,
}

fn mesh_of(m: &Value) -> Mesh {
    Mesh {
        points: serde_json::from_value(m["points"].clone()).unwrap(),
        tris: serde_json::from_value(m["triangle_indices"].clone()).unwrap(),
        volume: m["volume"].as_f64().unwrap(),
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// The distance from `p` to the triangle (a, b, c).
fn to_triangle(p: V3, a: V3, b: V3, c: V3) -> f64 {
    // project on the plane; if inside, that is the distance, else the nearest edge
    let n = cross(sub(b, a), sub(c, a));
    let nl = len(n);
    let seg = |s: V3, e: V3| {
        let d = sub(e, s);
        let t = (dot(sub(p, s), d) / dot(d, d).max(1e-300)).clamp(0.0, 1.0);
        len(sub(p, [s[0] + d[0] * t, s[1] + d[1] * t, s[2] + d[2] * t]))
    };
    let edges = seg(a, b).min(seg(b, c)).min(seg(c, a));
    if nl < 1e-12 {
        return edges;
    }
    let n = [n[0] / nl, n[1] / nl, n[2] / nl];
    let h = dot(sub(p, a), n);
    let q = [p[0] - n[0] * h, p[1] - n[1] * h, p[2] - n[2] * h];
    let inside = [(a, b), (b, c), (c, a)]
        .iter()
        .all(|&(s, e)| dot(cross(sub(e, s), sub(q, s)), n) >= -1e-9);
    if inside { h.abs() } else { edges }
}

fn distance_to_mesh(p: V3, m: &Mesh) -> f64 {
    let mut best = f64::MAX;
    for t in &m.tris {
        let c = t.map(|i| m.points[i]);
        // a triangle whose box is further than the best so far cannot be nearer
        let gap: f64 = (0..3)
            .map(|d| {
                let lo = c[0][d].min(c[1][d]).min(c[2][d]);
                let hi = c[0][d].max(c[1][d]).max(c[2][d]);
                (lo - p[d]).max(p[d] - hi).max(0.0).powi(2)
            })
            .sum::<f64>()
            .sqrt();
        if gap < best {
            best = best.min(to_triangle(p, c[0], c[1], c[2]));
        }
    }
    best
}

fn longest_edge(m: &Mesh) -> f64 {
    m.tris
        .iter()
        .flat_map(|t| (0..3).map(|k| len(sub(m.points[t[k]], m.points[t[(k + 1) % 3]]))))
        .fold(0.0, f64::max)
}

/// Triangles that turned inside out: the normal of a triangle points against the direction
/// from the centre of the skin to it by more than a body this size could explain is not the
/// test, a closed oriented surface is: every edge is used by two triangles, once each way.
fn closed_and_oriented(m: &Mesh) -> bool {
    use std::collections::HashMap;
    let mut uses: HashMap<(usize, usize), i32> = HashMap::new();
    for t in &m.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *uses.entry((a, b)).or_default() += 1;
        }
    }
    uses.iter()
        .all(|(&(a, b), &n)| n == 1 && uses.get(&(b, a)) == Some(&1))
}

/// A 200 x 200 x 200 box, centred on the z axis, standing on the XY plane.
fn box_rig() -> Rig {
    let mut rig = Rig::empty();
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [-100, -100], "corner2": [100, 100]}),
    );
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": SIDE}),
    );
    rig
}

/// A few strokes on the sides, away from where the cylinder will come.
fn sculpt_sides(rig: &mut Rig) -> Mesh {
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": CELLS}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "dents"}));
    for (at, depth) in [
        ([100.0, 60.0, 150.0], 8.0),
        ([-100.0, -60.0, 150.0], -6.0),
        ([40.0, 100.0, 160.0], 8.0),
        ([-40.0, -100.0, 170.0], 7.0),
        ([30.0, -30.0, 200.0], 6.0),
        // under the box, beside the strip the disc will cross: the bump reaches into the strip
        ([0.0, 40.0, 0.0], 6.0),
    ] {
        rig.ok(
            "sculpt.stroke",
            json!({"layer": "dents", "at_point": at, "radius": 30, "depth": depth}),
        );
    }
    mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})))
}

/// The disc of diameter 250 on the XZ plane through the middle of the box, 50 thick.
fn add_disc(rig: &mut Rig) {
    let sk = rig.ok("sketch.new", json!({"plane": "XZ"}))["sketch"].clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 125}),
    );
    let e = rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 50, "extent": "symmetric"}),
    );
    assert_eq!(e["built"], json!(true), "{e}");
}

/// How far the vertices of the bare skin (read from the sculpt with no layer shown) are from
/// the faces of the body.
fn off_the_body(rig: &mut Rig, points: &[V3]) -> f64 {
    let (_, built) = sf_part::commands::rebuilt(&mut rig.s, None).unwrap();
    // (bodies that touch are one shape for the skin)
    let all: Vec<&sf_kernel::Shape> = built
        .bodies
        .iter()
        .filter(|b| b.valid())
        .map(|b| &b.shape)
        .collect();
    let shape = if all.len() == 1 {
        all[0].clone()
    } else {
        sf_kernel::unify(&sf_kernel::fuse_all(&all).unwrap())
    };
    let faces = shape.faces().unwrap();
    points
        .iter()
        .map(|&p| {
            faces
                .iter()
                .filter_map(|f| f.face_project(p).ok().map(|q| q.distance))
                .fold(f64::MAX, f64::min)
        })
        .fold(0.0, f64::max)
}

/// What must hold for the skin after a feature changed the faces of the body: the skin is one
/// clean closed surface of edges no longer than twice the edge it was made with (no accordion),
/// no triangle is flipped against the bare skin, and the sculpt of `before` that lies away from
/// `changed` (a test for a place on a face the feature touched) is within a quarter of an edge
/// of the new skin. Returns the displaced mesh.
fn assert_clean(rig: &mut Rig, before: &Mesh, changed: impl Fn(V3) -> bool) -> Mesh {
    let after = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    let longest = longest_edge(&after);
    assert!(
        longest < 2.0 * EDGE,
        "longest edge {longest}, bound {}",
        2.0 * EDGE
    );
    assert!(closed_and_oriented(&after));
    assert!(after.volume > 0.0, "volume {}", after.volume);
    // no triangle turned the other way from the bare skin's
    rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "dents", "visible": false}),
    );
    let bare = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "dents", "visible": true}),
    );
    assert_eq!(
        bare.tris, after.tris,
        "the same skin with and without the layer"
    );
    let flipped = after
        .tris
        .iter()
        .filter(|t| {
            let n = |m: &Mesh| {
                cross(
                    sub(m.points[t[1]], m.points[t[0]]),
                    sub(m.points[t[2]], m.points[t[0]]),
                )
            };
            // (a triangle that has no area on the bare skin has no side to turn)
            len(n(&bare)) > 1e-6 && dot(n(&bare), n(&after)) <= 0.0
        })
        .count();
    assert_eq!(flipped, 0, "triangles turned inside out");
    // the new faces start flat: a point of the displaced skin far from the old surface lies on
    // the bare body
    let far = 4.0 * EDGE;
    let flat: Vec<V3> = after
        .points
        .iter()
        .copied()
        .step_by(7)
        .filter(|p| distance_to_mesh(*p, before) > far + 8.0)
        .collect();
    assert!(!flat.is_empty());
    let off = off_the_body(rig, &flat);
    assert!(
        off < 1e-6 * SIDE,
        "a new face is {off} off the body: the sculpt leaked onto it"
    );
    // the sculpt on what did not change is where it was
    let mut checked = 0;
    for p in before.points.iter().step_by(7) {
        if changed(*p) {
            continue;
        }
        checked += 1;
        let d = distance_to_mesh(*p, &after);
        assert!(
            d < 0.25 * EDGE,
            "the sculpt moved: {p:?} is {d} from the new skin"
        );
    }
    assert!(checked > 30, "{checked}");
    after
}

#[test]
fn a_cylinder_joined_to_a_sculpted_box_leaves_a_clean_skin_with_the_sculpt_in_place() {
    let mut rig = box_rig();
    let before = sculpt_sides(&mut rig);
    assert!(
        longest_edge(&before) < 2.0 * EDGE,
        "{}",
        longest_edge(&before)
    );
    add_disc(&mut rig);
    let disc = |p: V3| {
        p[1].abs() < 25.0 + 4.0 * EDGE && (p[0].powi(2) + p[2].powi(2)).sqrt() < 125.0 + 4.0 * EDGE
    };
    let after = assert_clean(&mut rig, &before, disc);
    // the skin is of the whole joined body: its volume is the box and the disc less the part of
    // the disc inside the box, within the sculpt (a few hundred mm3 each stroke)
    assert!(after.volume > 8.0e6, "{}", after.volume);
}

#[test]
fn the_bare_skin_of_the_grown_body_lies_on_the_body() {
    let mut rig = box_rig();
    sculpt_sides(&mut rig);
    add_disc(&mut rig);
    // with the layer hidden the skin is the bare frame
    rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "dents", "visible": false}),
    );
    let bare = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    let off = off_the_body(&mut rig, &bare.points);
    assert!(off < 1e-3 * SIDE, "a vertex is {off} from the body");
}

#[test]
fn undo_takes_the_new_skin_back_with_the_feature_and_redo_brings_both() {
    let mut rig = box_rig();
    let before = sculpt_sides(&mut rig);
    add_disc(&mut rig);
    let joined = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    assert_ne!(joined.points.len(), before.points.len());
    // the feature is one step, and the skin went with it
    assert_eq!(rig.s.undo().unwrap(), "feature.add_extrude");
    let back = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    assert_eq!(back.points, before.points);
    assert_eq!(back.tris, before.tris);
    assert_eq!(rig.s.redo().unwrap(), "feature.add_extrude");
    let again = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    assert_eq!(again.points, joined.points);
    assert_eq!(again.tris, joined.tris);
}

/// A hole of radius `hole_r` (a parameter) along the z axis through the box and the disc.
fn cut_hole(rig: &mut Rig, r: f64) {
    rig.ok("param.set", json!({"name": "hole_r", "expression": r}));
    let e = rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": "hole_r", "b": 400, "origin": [0, 0, -100],
               "operation": "cut"}),
    );
    assert_eq!(e["built"], json!(true), "{e}");
}

#[test]
fn a_hole_cut_through_the_sculpted_joined_body_leaves_a_clean_skin_and_follows_its_diameter() {
    let mut rig = box_rig();
    let before = sculpt_sides(&mut rig);
    add_disc(&mut rig);
    let joined = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    cut_hole(&mut rig, 15.0);
    let near_axis = |p: V3| p[0].hypot(p[1]) < 15.0 + 4.0 * EDGE;
    let disc = |p: V3| {
        p[1].abs() < 25.0 + 4.0 * EDGE && (p[0].powi(2) + p[2].powi(2)).sqrt() < 125.0 + 4.0 * EDGE
    };
    let cut = assert_clean(&mut rig, &before, |p| disc(p) || near_axis(p));
    // the hole took material away: the skin is of the body with the hole in it
    assert!(
        cut.volume < joined.volume,
        "{} against {}",
        cut.volume,
        joined.volume
    );
    // the wall of the hole is on the cylinder of radius 15 (bare skin)
    let bare = |rig: &mut Rig| {
        rig.ok(
            "sculpt.layer_set_visible",
            json!({"layer": "dents", "visible": false}),
        );
        let m = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
        rig.ok(
            "sculpt.layer_set_visible",
            json!({"layer": "dents", "visible": true}),
        );
        m
    };
    let wall = |m: &Mesh, r: f64| {
        let on_wall: Vec<f64> = m
            .points
            .iter()
            .filter(|p| p[2] > 20.0 && p[2] < 180.0 && p[0].hypot(p[1]) < r + 3.0)
            .map(|p| p[0].hypot(p[1]))
            .collect();
        assert!(on_wall.len() > 30, "{}", on_wall.len());
        on_wall.iter().fold(f64::MAX, |m, v| m.min(*v))
    };
    let b0 = bare(&mut rig);
    assert!((wall(&b0, 15.0) - 15.0).abs() < 1e-3, "{}", wall(&b0, 15.0));
    // the diameter is changed afterwards: the same faces, so the skin follows them
    rig.ok("param.set", json!({"name": "hole_r", "expression": 22}));
    let after = assert_clean(&mut rig, &before, |p| {
        disc(p) || p[0].hypot(p[1]) < 22.0 + 4.0 * EDGE
    });
    assert!(
        after.volume < cut.volume,
        "{} against {}",
        after.volume,
        cut.volume
    );
    let b1 = bare(&mut rig);
    assert!((wall(&b1, 22.0) - 22.0).abs() < 1e-3, "{}", wall(&b1, 22.0));
    assert_eq!(
        b1.tris, b0.tris,
        "following the hole keeps the skin, as it always did"
    );
}

// ------------------------------------------------------------------ BUG-07: a box on a box

/// A second box on the top face of the box (a sketch on that face, then an extrude of
/// `height`), `half` the half side of its square, with `operation`.
fn box_on_top(rig: &mut Rig, half: f64, height: f64, operation: &str) -> Value {
    let sk = rig.ok("sketch.new", json!({"face": {"near": [0.0, 0.0, SIDE]}}))["sketch"].clone();
    rig.ok(
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [-half, -half], "corner2": [half, half]}),
    );
    let e = rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": height, "operation": operation}),
    );
    assert_eq!(e["built"], json!(true), "{e}");
    e
}

fn top_of(m: &Mesh) -> f64 {
    m.points.iter().map(|p| p[2]).fold(f64::MIN, f64::max)
}

/// What the skin must be after the second box: clean, one closed surface over both boxes whose
/// bare form lies on the body, reaching `top`, the sculpt of the first box where it was.
fn assert_stacked(rig: &mut Rig, before: &Mesh, top: f64, changed: impl Fn(V3) -> bool) {
    let after = assert_clean(rig, before, changed);
    assert!(
        (top_of(&after) - top).abs() < 1.0,
        "the skin reaches {} and not {top}",
        top_of(&after)
    );
    rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "dents", "visible": false}),
    );
    let bare = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    let off = off_the_body(rig, &bare.points);
    assert!(off < 1e-3 * SIDE, "a vertex is {off} from the body");
    // the bare skin of the whole body: a vertex on the new top
    assert!(
        bare.points.iter().any(|p| (p[2] - top).abs() < 1e-6),
        "no vertex on the new top"
    );
}

/// The old top face and a margin: after a box of the same footprint it is inside the body.
fn old_top_same(p: V3) -> bool {
    p[2] > SIDE - 4.0 * EDGE && p[0].abs() < 100.0 - 1.0 && p[1].abs() < 100.0 - 1.0
}

#[test]
fn a_box_of_the_same_footprint_joined_on_top_is_covered_by_the_skin() {
    let mut rig = box_rig();
    let before = sculpt_sides(&mut rig);
    box_on_top(&mut rig, 100.0, 100.0, "join");
    assert_stacked(&mut rig, &before, 300.0, old_top_same);
}

#[test]
fn a_smaller_box_joined_on_top_is_covered_by_the_skin() {
    let mut rig = box_rig();
    let before = sculpt_sides(&mut rig);
    box_on_top(&mut rig, 50.0, 100.0, "join");
    let under = |p: V3| {
        p[2] > SIDE - 4.0 * EDGE && p[0].abs() < 50.0 + 4.0 * EDGE && p[1].abs() < 50.0 + 4.0 * EDGE
    };
    assert_stacked(&mut rig, &before, 300.0, under);
}

#[test]
fn a_second_body_touching_the_sculpted_one_is_covered_by_the_same_skin() {
    let mut rig = box_rig();
    let before = sculpt_sides(&mut rig);
    box_on_top(&mut rig, 100.0, 100.0, "new");
    assert_stacked(&mut rig, &before, 300.0, old_top_same);
}

#[test]
fn the_skin_over_two_boxes_undoes_redoes_and_follows_a_new_height() {
    let mut rig = box_rig();
    let before = sculpt_sides(&mut rig);
    box_on_top(&mut rig, 50.0, 100.0, "join");
    let joined = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    assert!((top_of(&joined) - 300.0).abs() < 1.0);
    assert_eq!(rig.s.undo().unwrap(), "feature.add_extrude");
    let back = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    assert_eq!(back.points, before.points);
    assert_eq!(rig.s.redo().unwrap(), "feature.add_extrude");
    let again = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    assert_eq!(again.points, joined.points);
    // the height of the second box changes afterwards: the same faces, the skin follows
    rig.ok(
        "feature.update",
        json!({"feature": "Extrude1", "set": {"distance": 60}}),
    );
    let lower = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
    assert!((top_of(&lower) - 260.0).abs() < 1.0, "{}", top_of(&lower));
    assert!(closed_and_oriented(&lower));
}

#[test]
fn a_saved_skin_over_two_boxes_opens_again_the_same() {
    for (n, operation) in ["join", "new"].into_iter().enumerate() {
        let dir = std::env::temp_dir().join(format!("sf-stack-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut rig = box_rig();
        rig.s.project_dir = Some(dir.clone());
        sculpt_sides(&mut rig);
        box_on_top(&mut rig, 50.0, 100.0, operation);
        let before = mesh_of(&rig.ok("sculpt.mesh", json!({"include_mesh": true})));
        rig.ok("document.save", json!({"path": "stack.sforge"}));
        let mut other = Rig::new();
        other.s.project_dir = Some(dir.clone());
        other.ok("document.open", json!({"path": "stack.sforge"}));
        let again = mesh_of(&other.ok("sculpt.mesh", json!({"include_mesh": true})));
        assert_eq!(again.points, before.points, "{operation}: to the bit");
        assert_eq!(again.tris, before.tris);
        assert!((top_of(&again) - 300.0).abs() < 1.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
