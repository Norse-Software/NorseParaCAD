#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Changing the frame: the stretch summary, the three stretch modes, loose offsets, re-bake,
//! retarget and remesh, with expectations worked out in the tests.

mod cmd_common;

use cmd_common::{Rig, close, num};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn cube(mode: &str, resolution: u32) -> Rig {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "s", "shape": "box", "width": 40, "depth": 40, "height": 40, "resolution": resolution}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "dents", "mode": mode}));
    rig
}

fn bump(rig: &mut Rig, radius: f64, depth: f64) -> Value {
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "centre": [0.5, 0.5, 1], "radius": radius, "depth": depth}),
    )
}

fn top(rig: &mut Rig) -> f64 {
    let m = rig.ok("sculpt.mesh", json!({}));
    num(&m["bbox"]["max"][2])
}

#[test]
fn the_stretch_summary_counts_the_anchors_that_were_pulled() {
    let mut rig = Rig::new();
    let n = 8u64;
    rig.ok(
        "sculpt.create",
        json!({"name": "s", "shape": "box", "width": 40, "depth": 40, "height": 40, "resolution": n}),
    );
    let out = rig.ok(
        "sculpt.resize_frame",
        json!({"width": 80, "threshold": 1.9}),
    );
    close(
        num(&out["volume"]),
        80.0 * 40.0 * 40.0,
        1e-6,
        "volume after",
    );
    // every edge along x is twice as long, no edge is stretched more; the points that have an
    // edge along x are all but the interior of the two faces across x: (n - 1)^2 each
    close(
        num(&out["stretch"]["max_ratio"]),
        2.0,
        1e-9,
        "largest ratio",
    );
    let anchors = 6 * n * n + 2;
    assert_eq!(out["stretch"]["anchors"], json!(anchors));
    assert_eq!(
        out["stretch"]["anchors_above"],
        json!(anchors - 2 * (n - 1) * (n - 1))
    );
    // above the largest ratio nothing counts; at the lowest every point with a stretched edge does
    let out = rig.ok(
        "sculpt.resize_frame",
        json!({"width": 160, "threshold": 2.5}),
    );
    assert_eq!(out["stretch"]["anchors_above"], json!(0));
    close(
        num(&out["stretch"]["max_ratio"]),
        2.0,
        1e-9,
        "ratio of the second step",
    );
    // a step that shrinks counts as stretching by the inverse
    let out = rig.ok(
        "sculpt.resize_frame",
        json!({"width": 80, "threshold": 1.9}),
    );
    close(
        num(&out["stretch"]["max_ratio"]),
        2.0,
        1e-9,
        "shrinking by half",
    );
    // all three dimensions at once from 80 x 40 x 40: the edges grow by 2 (x), 3 (y) and 0.5
    // (z, counted as 2), so 3 is the largest; no threshold given means 1.5
    let out = rig.ok(
        "sculpt.resize_frame",
        json!({"width": 160, "depth": 120, "height": 20}),
    );
    close(num(&out["stretch"]["max_ratio"]), 3.0, 1e-9, "y triples");
    assert_eq!(out["stretch"]["threshold"], json!(1.5));
}

#[test]
fn resizing_is_checked() {
    let mut rig = cube("keep_depth", 4);
    assert_eq!(
        rig.err("sculpt.resize_frame", json!({}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.resize_frame", json!({"width": 40}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.resize_frame", json!({"width": 0}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.resize_frame", json!({"radius": 3}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.resize_frame", json!({"width": 50, "threshold": 0}))["code"],
        "invalid_input"
    );
    let e = rig.err("sculpt.resize_frame", json!({"removed_faces": ["top"]}));
    assert!(e["hint"].as_str().unwrap().contains("min_x"), "{e}");
    close(rig.volume(), 64000.0, 1e-6, "unchanged by the refusals");
    rig.ok(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 5, "resolution": 2}),
    );
    let e = rig.err(
        "sculpt.resize_frame",
        json!({"sculpt": "ball", "height": 3}),
    );
    assert_eq!(e["code"], "invalid_input");
    let e = rig.err(
        "sculpt.resize_frame",
        json!({"sculpt": "ball", "removed_faces": ["side"]}),
    );
    assert_eq!(e["code"], "invalid_input");
    // a sphere can grow
    let out = rig.ok(
        "sculpt.resize_frame",
        json!({"sculpt": "ball", "radius": 10}),
    );
    close(
        num(&out["stretch"]["max_ratio"]),
        2.0,
        1e-9,
        "twice the radius",
    );
}

#[test]
fn keep_depth_keeps_the_millimetres_and_keep_proportions_grows_with_the_frame() {
    // a bump 4 mm high on the top of a cube 40 mm high; then the cube becomes 80 mm high
    let mut depth = cube("keep_depth", 40);
    bump(&mut depth, 8.0, 4.0);
    close(top(&mut depth), 44.0, 1e-9, "apex before");
    depth.ok("sculpt.resize_frame", json!({"height": 80}));
    close(top(&mut depth), 84.0, 1e-9, "keep_depth: still 4 mm");

    let mut prop = cube("keep_proportions", 40);
    bump(&mut prop, 8.0, 4.0);
    prop.ok("sculpt.resize_frame", json!({"height": 80}));
    close(
        top(&mut prop),
        88.0,
        1e-9,
        "keep_proportions: a tenth of the height, now 8 mm",
    );

    // free freezes the world vector: the offset is 4 mm up and stays so
    let mut free = cube("free", 40);
    bump(&mut free, 8.0, 4.0);
    free.ok("sculpt.resize_frame", json!({"height": 80}));
    close(top(&mut free), 84.0, 1e-9, "free: the world vector is kept");
}

#[test]
fn changing_the_mode_does_not_move_the_shape_but_changes_what_follows() {
    let mut rig = cube("keep_depth", 40);
    bump(&mut rig, 8.0, 4.0);
    let before = rig.volume();
    let out = rig.ok(
        "sculpt.layer_set_mode",
        json!({"layer": "dents", "mode": "keep_proportions"}),
    );
    assert_eq!(out["layer"]["mode"], json!("keep_proportions"));
    close(rig.volume(), before, 1e-9, "no jump when the mode changes");
    rig.ok("sculpt.resize_frame", json!({"height": 80}));
    close(
        top(&mut rig),
        88.0,
        1e-9,
        "followed the proportional rule from then on",
    );
    assert_eq!(
        rig.err(
            "sculpt.layer_set_mode",
            json!({"layer": "dents", "mode": "wavy"})
        )["code"],
        "invalid_input"
    );
}

#[test]
fn retarget_replays_the_brush_at_its_size_and_rebake_keeps_the_stretched_shape() {
    let (r, d) = (8.0, 3.0);
    let mut rig = cube("keep_depth", 40);
    let first = bump(&mut rig, r, d);
    let one = num(&first["stroke"]["volume_change"]);
    // the continuous value of a round bump: pi r^2 d / 3
    close(one, PI * r * r * d / 3.0, one * 0.03, "bump volume");

    // twice as wide: the same heights over twice the area, so twice the bump
    let wide = rig.ok("sculpt.resize_frame", json!({"width": 80}));
    let stretched = num(&wide["volume"]);
    close(
        stretched - 80.0 * 40.0 * 40.0,
        2.0 * one,
        2.0 * one * 0.02,
        "stretched bump",
    );

    // retarget: the stroke is replayed with its 8 mm radius, so it is one bump again
    let back = rig.ok("sculpt.retarget", json!({}));
    close(
        num(&back["volume"]) - 80.0 * 40.0 * 40.0,
        one,
        one * 0.06,
        "replayed bump",
    );
    assert_eq!(
        back["retargeted_anchors"].as_u64().unwrap(),
        back["layers"][0]["offsets"].as_u64().unwrap()
    );

    // go back to the stretched state through undo, then rebake and retarget: nothing replays
    rig.undo();
    close(rig.volume(), stretched, 1e-6, "undo of the retarget");
    let baked = rig.ok("sculpt.rebake", json!({}));
    close(
        num(&baked["volume"]),
        stretched,
        1e-6,
        "rebake does not change the shape",
    );
    assert!(baked["rebaked_anchors"].as_u64().unwrap() > 0);
    let again = rig.ok("sculpt.retarget", json!({}));
    close(
        num(&again["volume"]),
        stretched,
        1e-6,
        "retarget leaves a baked area alone",
    );
}

#[test]
fn a_region_limits_retarget_to_a_ball() {
    // two bumps far apart, the cube stretched, then only the area round the first replayed
    let mut rig = cube("keep_depth", 40);
    let one = num(&rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "centre": [0.25, 0.5, 1], "radius": 6, "depth": 3}),
    )["stroke"]["volume_change"]);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "centre": [0.75, 0.5, 1], "radius": 6, "depth": 3}),
    );
    let stretched = num(&rig.ok("sculpt.resize_frame", json!({"depth": 80}))["volume"]);
    let box_volume = 40.0 * 80.0 * 40.0;
    close(
        stretched - box_volume,
        4.0 * one,
        4.0 * one * 0.02,
        "both bumps twice as deep in the stretched direction",
    );
    // the ball is around the first bump (x = 10 mm on the top face), 12 mm across
    let out = rig.ok(
        "sculpt.retarget",
        json!({"point": [10, 40, 40], "radius": 12}),
    );
    // that bump is a normal one again, the other is still stretched
    close(
        num(&out["volume"]) - box_volume,
        one + 2.0 * one,
        one * 0.15,
        "one replayed, one stretched",
    );
    // half a region is refused
    assert_eq!(
        rig.err("sculpt.retarget", json!({"radius": 5}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.rebake", json!({"centre": [0.5, 0.5, 1]}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err(
            "sculpt.rebake",
            json!({"centre": [0.5, 0.5, 1], "radius": -1})
        )["code"],
        "invalid_input"
    );
}

#[test]
fn removing_a_face_makes_the_offsets_on_it_loose_and_they_can_come_back_or_move_or_go() {
    let (r, d) = (8.0, 3.0);
    let mut rig = cube("keep_depth", 40);
    let drawn = bump(&mut rig, r, d);
    let touched = drawn["stroke"]["affected_anchors"].as_u64().unwrap();
    assert!(touched > 100);
    let mut vol_with = num(&drawn["volume"]);

    let out = rig.ok("sculpt.resize_frame", json!({"removed_faces": ["max_z"]}));
    // all the points of the brush are interior points of the top face, which is gone
    assert_eq!(out["loose"]["total"], json!(touched));
    assert_eq!(
        out["loose"]["per_layer"][0],
        json!({"layer": "dents", "loose": touched})
    );
    let list = rig.ok("sculpt.loose_list", json!({}));
    assert_eq!(list["total"], json!(touched));
    assert_eq!(
        list["layers"][0]["anchors"].as_array().unwrap().len() as u64,
        touched
    );
    // the listed anchors are on the top face: z = n = 40
    for a in list["layers"][0]["anchors"].as_array().unwrap() {
        assert_eq!(a[2], json!(40));
    }
    assert_eq!(out["frame"]["removed_faces"], json!(["max_z"]));
    let one = rig.ok("sculpt.loose_list", json!({"layer": "dents"}));
    assert_eq!(one["total"], json!(touched));
    assert_eq!(
        rig.err("sculpt.loose_list", json!({"layer": "nope"}))["code"],
        "unknown_layer"
    );

    // putting the face back brings the offsets back: they were loose, not lost
    let restored = rig.ok("sculpt.resize_frame", json!({"removed_faces": []}));
    assert_eq!(restored["loose"]["total"], json!(0));
    close(num(&restored["volume"]), vol_with, 1e-6, "the bump is back");
    vol_with = num(&restored["volume"]);

    // re-attach one: the nearest points that still exist take it
    rig.ok("sculpt.resize_frame", json!({"removed_faces": ["max_z"]}));
    let first = list["layers"][0]["anchors"][0].clone();
    let one = rig.ok(
        "sculpt.loose_reattach",
        json!({"layer": "dents", "anchor": first}),
    );
    assert_eq!(one["reattached"]["moved"], json!(1));
    assert_eq!(one["reattached"]["still_loose"], json!(touched - 1));
    assert!(one["reattached"]["target"].is_array());
    // an anchor that is not loose (or was just moved) is refused, and `anchor` needs a layer
    assert_eq!(
        rig.err(
            "sculpt.loose_reattach",
            json!({"layer": "dents", "anchor": first})
        )["code"],
        "not_loose"
    );
    assert_eq!(
        rig.err("sculpt.loose_reattach", json!({"anchor": first}))["code"],
        "invalid_input"
    );
    // all of them
    let all = rig.ok("sculpt.loose_reattach", json!({}));
    assert_eq!(all["reattached"]["moved"], json!(touched - 1));
    assert_eq!(all["reattached"]["still_loose"], json!(0));
    assert_eq!(rig.ok("sculpt.loose_list", json!({}))["total"], json!(0));
    let _ = vol_with;

    // the other way out: delete them
    rig.undo();
    rig.undo();
    assert_eq!(
        rig.ok("sculpt.loose_list", json!({}))["total"],
        json!(touched)
    );
    let gone = rig.ok("sculpt.loose_delete", json!({}));
    assert_eq!(gone["deleted"], json!(touched));
    assert_eq!(gone["layers"][0]["offsets"], json!(0));
    assert_eq!(rig.ok("sculpt.loose_list", json!({}))["total"], json!(0));
    // and with nothing loose it is a no-step answer of zero
    assert_eq!(
        rig.ok("sculpt.loose_delete", json!({}))["deleted"],
        json!(0)
    );
}

#[test]
fn a_removed_face_opens_the_mesh_and_a_cylinder_has_its_own_faces() {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "can", "shape": "cylinder", "radius": 10, "height": 20, "resolution": 6}),
    );
    let closed = rig.ok("sculpt.health", json!({}));
    assert_eq!(closed["health"]["watertight"], json!(true));
    let out = rig.ok("sculpt.resize_frame", json!({"removed_faces": ["top"]}));
    assert_eq!(out["frame"]["removed_faces"], json!(["top"]));
    let open = rig.ok("sculpt.health", json!({}));
    assert_eq!(open["health"]["watertight"], json!(false));
    // the open rim of a 4 n = 24 sided cylinder: 24 edges used once
    assert_eq!(open["health"]["boundary_edges"], json!(24));
    assert_eq!(open["printable"], json!(false));
}

#[test]
fn remesh_changes_the_resolution_and_carries_the_layers() {
    let mut rig = cube("keep_depth", 20);
    let one = num(&bump(&mut rig, 8.0, 3.0)["stroke"]["volume_change"]);
    let out = rig.ok("sculpt.remesh", json!({"resolution": 40}));
    assert_eq!(out["resolution"], json!(40));
    assert_eq!(out["previous_resolution"], json!(20));
    assert_eq!(out["anchors"], json!(6 * 40 * 40 + 2));
    assert_eq!(out["layers"][0]["name"], json!("dents"));
    assert_eq!(out["layers"][0]["strokes"], json!(1));
    // the shape is carried over by position: the same bump within a few percent
    close(
        num(&out["volume"]) - 64000.0,
        one,
        one * 0.08,
        "bump after remesh",
    );
    // coarser works too, and zero or too fine is refused
    let coarse = rig.ok("sculpt.remesh", json!({"resolution": 10}));
    assert_eq!(coarse["anchors"], json!(6 * 100 + 2));
    assert_eq!(
        rig.err("sculpt.remesh", json!({"resolution": 0}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.remesh", json!({"resolution": 200}))["code"],
        "invalid_input"
    );
    // the strokes still replay on a new frame size after a remesh
    rig.ok("sculpt.resize_frame", json!({"width": 80}));
    let back = rig.ok("sculpt.retarget", json!({}));
    close(
        num(&back["volume"]) - 128000.0,
        one,
        one * 0.3,
        "replayed on the coarse skin",
    );
}

#[test]
fn a_face_stays_removed_when_the_size_changes_later() {
    let mut rig = cube("keep_depth", 4);
    rig.ok(
        "sculpt.resize_frame",
        json!({"removed_faces": ["min_x", "max_z"]}),
    );
    let out = rig.ok("sculpt.resize_frame", json!({"width": 50}));
    assert_eq!(out["frame"]["removed_faces"], json!(["min_x", "max_z"]));
    assert_eq!(out["frame"]["width"], json!(50.0));
    // the same for a cylinder
    rig.ok(
        "sculpt.create",
        json!({"name": "can", "shape": "cylinder", "radius": 10, "height": 20, "resolution": 4}),
    );
    rig.ok(
        "sculpt.resize_frame",
        json!({"sculpt": "can", "removed_faces": ["top"]}),
    );
    let out = rig.ok(
        "sculpt.resize_frame",
        json!({"sculpt": "can", "height": 30}),
    );
    assert_eq!(out["frame"]["removed_faces"], json!(["top"]));
    // and an empty list puts them all back
    let out = rig.ok(
        "sculpt.resize_frame",
        json!({"sculpt": "can", "removed_faces": []}),
    );
    assert_eq!(out["frame"]["removed_faces"], json!([]));
}
