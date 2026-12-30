#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Brushes that stop at surfaces (`brush.collide`, on by default): a stroke must not push the
//! skin through another part of itself. The crossings are counted by the oracle in
//! `oracle/mod.rs` (a separating-axis test written for these tests), never by the engine.

mod cmd_common;
mod oracle;

use cmd_common::{Rig, num};
use oracle::{V3, closed_and_oriented, crossing_pairs};
use serde_json::{Value, json};

/// A plate 30 x 30 x 4 with 1 mm cells across (the box spans 0..30, 0..30, 0..4).
fn plate() -> Rig {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "plate", "shape": "box", "width": 30, "depth": 30, "height": 4, "resolution": 30}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    rig
}

fn mesh(rig: &mut Rig) -> (Vec<V3>, Vec<[usize; 3]>) {
    let m = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    (
        serde_json::from_value(m["points"].clone()).unwrap(),
        serde_json::from_value(m["triangle_indices"].clone()).unwrap(),
    )
}

fn crossings(rig: &mut Rig) -> usize {
    let (p, t) = mesh(rig);
    assert!(closed_and_oriented(&t));
    crossing_pairs(&p, &t)
}

/// The number of the vertex of the top face over the middle of the plate (read on the bare
/// plate; the numbering of the mesh does not change with strokes).
fn top_middle_index(rig: &mut Rig) -> usize {
    let (p, _) = mesh(rig);
    p.iter()
        .position(|q| {
            (q[0] - 15.0).abs() < 1e-9 && (q[1] - 15.0).abs() < 1e-9 && (q[2] - 4.0).abs() < 1e-9
        })
        .unwrap()
}

fn z_of(rig: &mut Rig, i: usize) -> f64 {
    mesh(rig).0[i][2]
}

/// A dent at the middle of the top, 10 mm deep, with a brush too small to reach the bottom
/// face (radius 3.5 against a wall 4 thick): it goes through the bottom unless it is stopped.
fn dent(collide: Option<bool>) -> Value {
    let mut brush = json!({"kind": "draw"});
    if let Some(c) = collide {
        brush["collide"] = json!(c);
    }
    json!({"layer": "a", "at_point": [15, 15, 4], "radius": 3.5, "depth": -10, "brush": brush})
}

#[test]
fn the_oracle_tells_crossing_triangles_from_touching_ones() {
    oracle::self_check();
}

#[test]
fn without_collide_a_deep_dent_goes_through_the_plate_and_the_oracle_sees_it() {
    let mut rig = plate();
    assert_eq!(crossings(&mut rig), 0, "the bare plate is clean");
    let top = top_middle_index(&mut rig);
    let r = rig.ok("sculpt.stroke", dent(Some(false)));
    assert_eq!(r["stroke"]["stopped"], json!(false));
    let z = z_of(&mut rig, top);
    assert!((z - (4.0 - 10.0)).abs() < 1e-9, "the full dent: {z}");
    assert!(crossings(&mut rig) > 0, "the dent pokes through the bottom");
}

#[test]
fn a_deep_dent_stops_at_the_far_side_of_the_plate() {
    let mut rig = plate();
    let top = top_middle_index(&mut rig);
    let r = rig.ok("sculpt.stroke", dent(None));
    assert_eq!(r["stroke"]["stopped"], json!(true), "{r}");
    let kept = num(&r["stroke"]["kept"]);
    // the middle reaches the bottom (z = 0) at 4/10 of the depth
    assert!(kept > 0.35 && kept <= 0.4 + 1e-9, "kept {kept}");
    assert_eq!(crossings(&mut rig), 0, "no triangle crosses another");
    let z = z_of(&mut rig, top);
    assert!(
        z > -1e-6 && z < 0.2,
        "the dent went down to the far side: {z}"
    );
}

#[test]
fn a_mild_stroke_is_the_same_with_and_without_collide() {
    let mut a = plate();
    let mut b = plate();
    let mild = |c: bool| {
        json!({"layer": "a", "at_point": [10, 12, 4], "radius": 6, "depth": 1.5,
               "brush": {"kind": "draw", "collide": c}})
    };
    let ra = a.ok("sculpt.stroke", mild(true));
    b.ok("sculpt.stroke", mild(false));
    assert_eq!(ra["stroke"]["stopped"], json!(false));
    assert_eq!(num(&ra["stroke"]["kept"]), 1.0);
    assert_eq!(mesh(&mut a), mesh(&mut b), "to the bit");
}

#[test]
fn a_grab_into_the_plate_with_mirror_symmetry_stops_both_instances() {
    let mut rig = plate();
    let (bare, _) = mesh(&mut rig);
    let at = |x: f64| {
        bare.iter()
            .position(|q| {
                (q[0] - x).abs() < 1e-9 && (q[1] - 15.0).abs() < 1e-9 && (q[2] - 4.0).abs() < 1e-9
            })
            .unwrap()
    };
    let (left, right) = (at(8.0), at(22.0));
    let r = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [8, 15, 4], "radius": 3.5, "drag": [0, 0, -12],
               "brush": {"kind": "grab"}, "symmetry": {"mirror": ["x"]}}),
    );
    assert_eq!(r["stroke"]["instances"], json!(2));
    assert_eq!(r["stroke"]["stopped"], json!(true));
    assert_eq!(crossings(&mut rig), 0);
    let (p, _) = mesh(&mut rig);
    for i in [left, right] {
        let z = p[i][2];
        assert!(
            z > -1e-6 && z < 0.5,
            "the grab at {:?} went most of the way: {z}",
            bare[i]
        );
    }
}

#[test]
fn an_inflate_that_would_push_a_cap_through_the_ball_is_stopped() {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 20, "resolution": 10}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    let (p, t) = mesh(&mut rig);
    assert_eq!(crossing_pairs(&p, &t), 0);
    let top = p
        .iter()
        .copied()
        .max_by(|a, b| a[2].total_cmp(&b[2]))
        .unwrap();
    let bottom = p.iter().map(|q| q[2]).fold(f64::MAX, f64::min);
    let r = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": top, "radius": 15, "depth": -90,
               "brush": {"kind": "inflate"}}),
    );
    assert_eq!(r["stroke"]["stopped"], json!(true), "{r}");
    assert_eq!(crossings(&mut rig), 0);
    // the cap went in a long way, but not out through the bottom
    let now = top_middle_of(&mut rig, top);
    assert!(now[2] < top[2] - 10.0, "the cap moved: {now:?}");
    assert!(now[2] > bottom, "not through the bottom: {now:?}");
}

/// The vertex nearest to where `was` was, by x and y, among those on the upper half.
fn top_middle_of(rig: &mut Rig, was: V3) -> V3 {
    let (p, _) = mesh(rig);
    p.into_iter()
        .filter(|q| (q[0] - was[0]).abs() < 1e-6 && (q[1] - was[1]).abs() < 1e-6)
        .max_by(|a, b| a[2].total_cmp(&b[2]))
        .unwrap()
}

#[test]
fn a_run_of_dabs_that_drags_deeper_and_deeper_never_crosses() {
    let mut rig = plate();
    let strokes: Vec<Value> = (0..12)
        .map(|k| {
            json!({"layer": "a", "at_point": [9.0 + k as f64, 15, 4], "radius": 3.5, "depth": -1.5})
        })
        .collect();
    let r = rig.ok("sculpt.strokes", json!({"strokes": strokes}));
    assert!(num(&r["strokes"]["stopped"]) >= 1.0, "{r}");
    assert_eq!(crossings(&mut rig), 0);
}

#[test]
fn a_stopped_stroke_replays_to_the_same_shape_and_undoes() {
    let mut rig = plate();
    let before = mesh(&mut rig);
    rig.ok("sculpt.stroke", dent(None));
    let dented = mesh(&mut rig);
    // the stroke is stored with the strength it kept: a replay makes the same dent
    rig.ok("sculpt.retarget", json!({}));
    let (p, t) = mesh(&mut rig);
    assert_eq!(t, dented.1);
    let worst = p
        .iter()
        .zip(&dented.0)
        .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max))
        .fold(0.0, f64::max);
    assert!(worst < 1e-9, "the replay is {worst} off");
    // (a retarget that changes nothing is no step of its own)
    let mut last = rig.undo();
    if last == "sculpt.retarget" {
        last = rig.undo();
    }
    assert_eq!(last, "sculpt.stroke");
    assert_eq!(mesh(&mut rig), before);
}

#[test]
fn crossings_that_were_there_do_not_stop_a_stroke_elsewhere() {
    let mut rig = plate();
    rig.ok("sculpt.stroke", dent(Some(false)));
    let had = crossings(&mut rig);
    assert!(had > 0);
    let r = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [5, 5, 4], "radius": 3, "depth": 1}),
    );
    assert_eq!(r["stroke"]["stopped"], json!(false), "{r}");
    assert_eq!(crossings(&mut rig), had);
}

/// The layers of the plate as the store has them, as text (every number to the bit).
fn stored_layers(rig: &mut Rig) -> (sf_sculpt::Document, String) {
    let (_, e) = rig.s.entry(None).unwrap();
    let store = sf_sculpt::commands::store::Store::shared(&e.doc).unwrap();
    let sc = store.sculpts[0].sculpt.clone();
    let text = serde_json::to_string(&sc.layers).unwrap();
    (sc, text)
}

#[test]
fn a_guard_kept_between_commands_stops_strokes_as_a_guard_made_for_each_did() {
    // the session keeps the collision guard from one stroke to the next (perf track A); before,
    // every command made one anew: the same strokes made through the library with a new guard
    // for each must give the same layers, to the bit, also across an undo and a stroke made
    // without collide
    use sf_sculpt::brush::{BrushKind, BrushSpec, Falloff, Symmetry, apply_with};
    use sf_sculpt::collide::Guard;
    use sf_sculpt::layer::Reach;
    let mut rig = plate();
    let (doc, _) = stored_layers(&mut rig);
    let model = sf_sculpt::Rig::analytic(&doc).unwrap();
    let reach = Reach::of(&model.skin, &*model.frame);
    let mut layers = doc.layers.clone();
    let mut history: Vec<Vec<sf_sculpt::Layer>> = Vec::new();
    // kind, radius, depth, drag, collide
    type Step<'a> = (&'a str, f64, f64, Option<[f64; 3]>, bool);
    let strokes: [Step; 10] = [
        ("draw", 3.5, -10.0, None, true),
        ("draw", 3.0, -6.0, None, true),
        ("inflate", 4.0, -5.0, None, true),
        ("grab", 3.0, 0.0, Some([0.0, 0.0, -8.0]), true),
        ("draw", 2.0, 0.8, None, false),
        ("smooth", 5.0, 0.0, None, true),
        ("draw", 3.5, -10.0, None, true),
        ("flatten", 4.0, 0.0, None, true),
        ("pinch", 4.0, 0.0, None, true),
        ("draw", 3.5, -12.0, None, true),
    ];
    let mut stopped = 0;
    for (k, &(kind, radius, depth, drag, collide)) in strokes.iter().enumerate() {
        let centre = [0.3 + 0.04 * k as f64, 0.5 - 0.02 * k as f64, 1.0];
        let mut args = json!({"layer": "a", "centre": centre, "radius": radius, "depth": depth,
                              "brush": {"kind": kind, "collide": collide}});
        if let Some(d) = drag {
            args["drag"] = json!(d);
        }
        if kind == "pinch" || kind == "smooth" || kind == "flatten" {
            args.as_object_mut().unwrap().remove("depth");
        }
        let r = rig.ok("sculpt.stroke", args);
        let spec = BrushSpec {
            kind: serde_json::from_value::<BrushKind>(json!(kind)).unwrap(),
            radius,
            depth: if args_has_depth(kind) { depth } else { 0.0 },
            strength: 1.0,
            falloff: Falloff::Smooth,
            drag,
            collide,
        };
        history.push(layers.clone());
        let mut guard = collide.then(|| Guard::new(&model.skin, &*model.frame, &layers));
        let a = apply_with(
            &mut layers,
            0,
            &model.skin,
            &*model.frame,
            centre,
            &spec,
            &Symmetry::default(),
            Some(&reach),
            guard.as_mut(),
        );
        assert_eq!(r["stroke"]["stopped"], json!(a.stopped > 0), "stroke {k}");
        stopped += a.stopped;
        let (_, text) = stored_layers(&mut rig);
        assert!(
            text == serde_json::to_string(&layers).unwrap(),
            "stroke {k}: the layers differ"
        );
        if k == 3 || k == 7 {
            rig.undo();
            layers = history.pop().unwrap();
            let (_, text) = stored_layers(&mut rig);
            assert!(
                text == serde_json::to_string(&layers).unwrap(),
                "undo after {k}"
            );
        }
    }
    assert!(stopped > 0, "some strokes were held back");
}

fn args_has_depth(kind: &str) -> bool {
    !matches!(kind, "pinch" | "smooth" | "flatten")
}
