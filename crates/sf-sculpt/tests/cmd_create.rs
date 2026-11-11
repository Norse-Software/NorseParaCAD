#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The commands that make sculpts and layers: expectations are worked out here from the
//! shapes (box volume, polygon prisms, the frustums of a sphere's rings), not taken from the
//! code.

mod cmd_common;

use cmd_common::{Rig, close, num};
use serde_json::json;
use std::f64::consts::PI;

#[test]
fn a_box_sculpt_has_the_volume_of_the_box_and_the_anchors_of_the_grid() {
    let mut rig = Rig::new();
    let out = rig.ok(
        "sculpt.create",
        json!({"name": "block", "shape": "box", "width": 10, "depth": 20, "height": 30, "resolution": 4}),
    );
    close(num(&out["volume"]), 10.0 * 20.0 * 30.0, 1e-9, "box volume");
    // a closed grid on a box with n cells an edge has 6 n^2 + 2 points and 12 n^2 triangles
    assert_eq!(out["anchors"], json!(6 * 16 + 2));
    assert_eq!(out["triangles"], json!(12 * 16));
    assert_eq!(out["resolution"], json!(4));
    assert_eq!(out["frame"]["shape"], json!("box"));
    assert_eq!(out["layers"], json!([]));
}

#[test]
fn a_cylinder_sculpt_is_a_polygon_prism() {
    let mut rig = Rig::new();
    let out = rig.ok(
        "sculpt.create",
        json!({"name": "can", "shape": "cylinder", "radius": 5, "height": 12, "resolution": 3}),
    );
    // 4 n = 12 sides around: the area of a regular 12-gon with circumradius 5 times the height
    let sides = 12.0;
    let polygon = 0.5 * sides * 25.0 * (2.0 * PI / sides).sin();
    close(num(&out["volume"]), polygon * 12.0, 1e-9, "prism volume");
}

#[test]
fn a_sphere_sculpt_is_a_stack_of_frustums() {
    let mut rig = Rig::new();
    let out = rig.ok(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 10, "resolution": 4}),
    );
    // rings of 16 points at the polar angles pi j / 8; between two rings the solid is a frustum
    // of similar regular polygons, h / 3 (A1 + A2 + sqrt(A1 A2)); at the poles a cone
    let (m, r) = (16.0, 10.0);
    let area = |rho: f64| 0.5 * m * rho * rho * (2.0 * PI / m).sin();
    let mut volume = 0.0;
    for j in 0..8 {
        let (p0, p1) = (PI * f64::from(j) / 8.0, PI * f64::from(j + 1) / 8.0);
        let h = r * (p0.cos() - p1.cos());
        let (a0, a1) = (area(r * p0.sin()), area(r * p1.sin()));
        volume += h / 3.0 * (a0 + a1 + (a0 * a1).sqrt());
    }
    close(num(&out["volume"]), volume, 1e-8, "sphere skin volume");
    assert!(num(&out["volume"]) < 4.0 / 3.0 * PI * 1000.0);
}

#[test]
fn bad_input_is_refused_and_says_what_to_do() {
    let mut rig = Rig::new();
    let box_args = |extra: serde_json::Value| {
        let mut v = json!({"name": "b", "shape": "box", "width": 1, "depth": 1, "height": 1});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };
    assert_eq!(
        rig.err("sculpt.create", box_args(json!({"width": 0})))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.create", box_args(json!({"width": -2})))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.create", box_args(json!({"resolution": 0})))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.create", box_args(json!({"resolution": 97})))["code"],
        "invalid_input"
    );
    let e = rig.err("sculpt.create", box_args(json!({"radius": 3})));
    assert!(
        e["message"].as_str().unwrap().contains("does not apply"),
        "{e}"
    );
    let e = rig.err(
        "sculpt.create",
        json!({"name": "c", "shape": "cylinder", "radius": 3}),
    );
    assert!(
        e["message"].as_str().unwrap().contains("needs `height`"),
        "{e}"
    );
    assert_eq!(
        rig.err("sculpt.create", box_args(json!({"name": "  "})))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.create", box_args(json!({"shape": "cone"})))["code"],
        "invalid_input"
    );
    // nothing was made by any of it
    assert_eq!(rig.ok("sculpt.list", json!({}))["count"], json!(0));
    rig.ok("sculpt.create", box_args(json!({})));
    let e = rig.err("sculpt.create", box_args(json!({})));
    assert_eq!(e["code"], "sculpt_exists");
    assert!(e["hint"].as_str().unwrap().contains("b"));
}

#[test]
fn a_sculpt_is_found_by_name_or_as_the_only_one() {
    let mut rig = Rig::new();
    let e = rig.err("sculpt.layer_add", json!({"name": "a"}));
    assert_eq!(e["code"], "no_sculpt");
    for name in ["one", "two"] {
        rig.ok(
            "sculpt.create",
            json!({"name": name, "shape": "sphere", "radius": 5, "resolution": 2}),
        );
    }
    let e = rig.err("sculpt.layer_add", json!({"name": "a"}));
    assert_eq!(e["code"], "ambiguous_sculpt");
    assert!(e["hint"].as_str().unwrap().contains("one, two"));
    let e = rig.err("sculpt.layer_add", json!({"sculpt": "three", "name": "a"}));
    assert_eq!(e["code"], "unknown_sculpt");
    rig.ok("sculpt.layer_add", json!({"sculpt": "two", "name": "a"}));
    let list = rig.ok("sculpt.list", json!({}));
    assert_eq!(list["sculpts"][0]["layers"], json!([]));
    assert_eq!(list["sculpts"][1]["layers"][0]["name"], json!("a"));
    // delete takes one away and says what is left
    let gone = rig.ok("sculpt.delete", json!({"sculpt": "one"}));
    assert_eq!(gone["remaining"], json!(["two"]));
    assert_eq!(rig.ok("sculpt.list", json!({}))["count"], json!(1));
    // a document that is not open
    let e = rig.err("sculpt.list", json!({"doc": "doc9"}));
    assert_eq!(e["code"], "unknown_document");
}

fn rig_with_layer() -> Rig {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "s", "shape": "box", "width": 40, "depth": 40, "height": 40, "resolution": 40}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "dents"}));
    rig
}

#[test]
fn layers_are_added_renamed_and_removed_with_their_settings() {
    let mut rig = rig_with_layer();
    let l = rig.ok(
        "sculpt.layer_add",
        json!({"name": "bumps", "mode": "keep_proportions", "weight": 0.25, "visible": false}),
    );
    assert_eq!(
        l["layer"],
        json!({"name": "bumps", "mode": "keep_proportions", "weight": 0.25, "visible": false,
               "offsets": 0, "strokes": 0, "loose": 0})
    );
    let first = rig.ok("sculpt.list", json!({}));
    assert_eq!(
        first["sculpts"][0]["layers"][0]["mode"],
        json!("keep_depth")
    );
    assert_eq!(first["sculpts"][0]["layers"][0]["weight"], json!(1.0));
    assert_eq!(first["sculpts"][0]["layers"][0]["visible"], json!(true));

    assert_eq!(
        rig.err("sculpt.layer_add", json!({"name": "bumps"}))["code"],
        "layer_exists"
    );
    assert_eq!(
        rig.err("sculpt.layer_add", json!({"name": ""}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.layer_add", json!({"name": "w", "weight": 1.5}))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.layer_add", json!({"name": "w", "mode": "sideways"}))["code"],
        "invalid_input"
    );

    rig.ok(
        "sculpt.layer_rename",
        json!({"layer": "bumps", "new_name": "hail"}),
    );
    let e = rig.err(
        "sculpt.layer_rename",
        json!({"layer": "bumps", "new_name": "x"}),
    );
    assert_eq!(e["code"], "unknown_layer");
    assert!(e["hint"].as_str().unwrap().contains("dents, hail"));
    let e = rig.err(
        "sculpt.layer_rename",
        json!({"layer": "hail", "new_name": "dents"}),
    );
    assert_eq!(e["code"], "layer_exists");
    let removed = rig.ok("sculpt.layer_remove", json!({"layer": "hail"}));
    assert_eq!(removed["layers"], json!(["dents"]));
    assert_eq!(
        rig.err("sculpt.layer_remove", json!({"layer": "hail"}))["code"],
        "unknown_layer"
    );
}

/// The volume a round stroke of the given depth and radius adds on the top face of a cube
/// whose skin has 1 mm cells: each point of the grid moves up by depth times the fall-off
/// (1 - (d / r)^2)^2 and owns, on average, one square millimetre of the face.
fn expected_bump(radius: f64, depth: f64, cells: i32) -> (f64, usize) {
    let mut sum = 0.0;
    let mut count = 0;
    for i in 0..=cells {
        for j in 0..=cells {
            let d2 = f64::from((i - cells / 2).pow(2) + (j - cells / 2).pow(2));
            if d2 < radius * radius {
                sum += depth * (1.0 - d2 / (radius * radius)).powi(2);
                count += 1;
            }
        }
    }
    (sum, count)
}

#[test]
fn a_stroke_adds_the_volume_of_the_brush_and_counts_the_anchors_it_touches() {
    let mut rig = rig_with_layer();
    let base = 40.0 * 40.0 * 40.0;
    close(rig.volume(), base, 1e-6, "volume before");
    let out = rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "centre": [0.5, 0.5, 1], "radius": 10, "depth": 3}),
    );
    let (sum, count) = expected_bump(10.0, 3.0, 40);
    assert_eq!(out["stroke"]["affected_anchors"], json!(count));
    // the grid sum and the integral pi r^2 d / 3 agree; the volume change matches both
    let integral = PI * 100.0 * 3.0 / 3.0;
    close(
        sum,
        integral,
        integral * 0.01,
        "the test's own two estimates agree",
    );
    let change = num(&out["stroke"]["volume_change"]);
    close(change, sum, sum * 0.02, "volume change");
    close(
        change,
        integral,
        integral * 0.02,
        "volume change against the integral",
    );
    close(
        num(&out["volume"]),
        base + change,
        1e-6,
        "volume = before + change",
    );
    assert_eq!(out["layers"][0]["strokes"], json!(1));
    assert_eq!(out["layers"][0]["offsets"], json!(count));
    assert_eq!(out["stroke"]["strokes_on_layer"], json!(1));
    // the other way: a negative depth takes the same volume out
    let mut rig = rig_with_layer();
    let out = rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "centre": [0.5, 0.5, 1], "radius": 10, "depth": -3}),
    );
    close(
        num(&out["stroke"]["volume_change"]),
        -change,
        change * 0.001,
        "cut",
    );
}

#[test]
fn a_stroke_from_a_world_point_lands_on_the_same_place_as_the_parameter() {
    let mut a = rig_with_layer();
    let mut b = rig_with_layer();
    let by_centre = a.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "centre": [0.5, 0.5, 1], "radius": 6, "depth": 2}),
    );
    // a point above the top face is moved to the nearest place on the frame
    let by_point = b.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "point": [20, 20, 55], "radius": 6, "depth": 2}),
    );
    close(
        num(&by_centre["volume"]),
        num(&by_point["volume"]),
        1e-9,
        "same volume",
    );
    assert_eq!(by_centre["stroke"]["centre"], by_point["stroke"]["centre"]);
}

#[test]
fn a_drag_moves_the_area_sideways_as_well() {
    let mut rig = rig_with_layer();
    let before = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "centre": [0.5, 0.5, 1], "radius": 8, "depth": 0, "drag": [3, 0, 0]}),
    );
    let after = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    let (pb, pa) = (
        before["points"].as_array().unwrap(),
        after["points"].as_array().unwrap(),
    );
    assert_eq!(pb.len(), pa.len());
    // every point inside the brush moves in x by 3 mm times its fall-off, and nowhere else
    let (mut shift_x, mut shift_y, mut shift_z) = (0.0, 0.0, 0.0);
    for (a, b) in pa.iter().zip(pb) {
        shift_x += num(&a[0]) - num(&b[0]);
        shift_y += num(&a[1]) - num(&b[1]);
        shift_z += num(&a[2]) - num(&b[2]);
    }
    let (sum_w, _) = expected_bump(8.0, 1.0, 40);
    close(shift_x, 3.0 * sum_w, 1e-6, "total sideways shift");
    close(shift_y, 0.0, 1e-9, "no shift in y");
    close(shift_z, 0.0, 1e-9, "no lift");
}

#[test]
fn strokes_are_checked() {
    let mut rig = rig_with_layer();
    let stroke = |extra: serde_json::Value| {
        let mut v = json!({"layer": "dents", "centre": [0.5, 0.5, 1], "radius": 5, "depth": 1});
        for (k, x) in extra.as_object().unwrap() {
            if x.is_null() {
                v.as_object_mut().unwrap().remove(k);
            } else {
                v[k] = x.clone();
            }
        }
        v
    };
    assert_eq!(
        rig.err("sculpt.stroke", stroke(json!({"layer": "nope"})))["code"],
        "unknown_layer"
    );
    assert_eq!(
        rig.err("sculpt.stroke", stroke(json!({"radius": 0})))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.stroke", stroke(json!({"radius": -1})))["code"],
        "invalid_input"
    );
    // the middle of the cube is not on its surface
    let e = rig.err("sculpt.stroke", stroke(json!({"centre": [0.5, 0.5, 0.5]})));
    assert_eq!(e["code"], "not_on_surface");
    assert!(e["hint"].as_str().unwrap().contains("at least one"));
    assert_eq!(
        rig.err("sculpt.stroke", stroke(json!({"centre": [0.5, 0.5, 1.5]})))["code"],
        "not_on_surface"
    );
    assert_eq!(
        rig.err("sculpt.stroke", stroke(json!({"centre": null})))["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err("sculpt.stroke", stroke(json!({"point": [1, 1, 1]})))["code"],
        "invalid_input"
    );
    // nothing was changed by the refused ones
    close(rig.volume(), 64000.0, 1e-6, "volume");
    assert_eq!(
        rig.ok("sculpt.list", json!({}))["sculpts"][0]["layers"][0]["strokes"],
        json!(0)
    );
    // a cylinder: a place inside the solid is refused, the side and the caps are fine
    rig.ok(
        "sculpt.create",
        json!({"name": "can", "shape": "cylinder", "radius": 10, "height": 20, "resolution": 8}),
    );
    rig.ok("sculpt.layer_add", json!({"sculpt": "can", "name": "l"}));
    let at = |c: serde_json::Value| json!({"sculpt": "can", "layer": "l", "centre": c, "radius": 3, "depth": 1});
    rig.ok("sculpt.stroke", at(json!([0.25, 0.5, 1])));
    rig.ok("sculpt.stroke", at(json!([0.0, 1.0, 0.0])));
    assert_eq!(
        rig.err("sculpt.stroke", at(json!([0.25, 0.5, 0.5])))["code"],
        "not_on_surface"
    );
}

#[test]
fn weight_scales_the_layer_and_hiding_takes_it_out() {
    let mut rig = rig_with_layer();
    let out = rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "centre": [0.5, 0.5, 1], "radius": 10, "depth": 3}),
    );
    let full = num(&out["stroke"]["volume_change"]);
    // the top face points only move straight up, so the volume is linear in the weight
    let half = rig.ok(
        "sculpt.layer_set_weight",
        json!({"layer": "dents", "weight": 0.5}),
    );
    close(
        num(&half["volume"]) - 64000.0,
        full / 2.0,
        1e-6,
        "half weight",
    );
    let zero = rig.ok(
        "sculpt.layer_set_weight",
        json!({"layer": "dents", "weight": 0}),
    );
    close(num(&zero["volume"]), 64000.0, 1e-6, "no weight");
    rig.ok(
        "sculpt.layer_set_weight",
        json!({"layer": "dents", "weight": 1}),
    );
    let hidden = rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "dents", "visible": false}),
    );
    close(num(&hidden["volume"]), 64000.0, 1e-6, "hidden");
    assert_eq!(
        hidden["layer"]["strokes"],
        json!(1),
        "a hidden layer keeps its strokes"
    );
    let shown = rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "dents", "visible": true}),
    );
    close(num(&shown["volume"]) - 64000.0, full, 1e-6, "shown again");
    assert_eq!(
        rig.err(
            "sculpt.layer_set_weight",
            json!({"layer": "dents", "weight": 1.01})
        )["code"],
        "invalid_input"
    );
    assert_eq!(
        rig.err(
            "sculpt.layer_set_weight",
            json!({"layer": "dents", "weight": -0.1})
        )["code"],
        "invalid_input"
    );
    // two layers add up
    rig.ok("sculpt.layer_add", json!({"name": "more"}));
    let both = rig.ok(
        "sculpt.stroke",
        json!({"layer": "more", "centre": [0.5, 0.5, 1], "radius": 10, "depth": 3}),
    );
    close(
        num(&both["volume"]) - 64000.0,
        2.0 * full,
        1e-6,
        "two layers",
    );
}

#[test]
fn the_resolution_defaults_to_sixteen_cells() {
    let mut rig = Rig::new();
    let out = rig.ok(
        "sculpt.create",
        json!({"name": "b", "shape": "box", "width": 1, "depth": 1, "height": 1}),
    );
    assert_eq!(out["resolution"], json!(16));
    assert_eq!(out["anchors"], json!(6 * 16 * 16 + 2));
}
