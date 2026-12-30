#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `sculpt.voxel_remesh` on a sculpt on a body (feature 6.14, BUG-12 4.2): a new, even, closed skin
//! over the shape as it is, anchored to the body where the old skin was, with the layers carried
//! over. Checked against the plate's own numbers (60 x 40 x 10 mm, 24000 mm3), the distance
//! between the old and the new surface, and the plate made wider afterwards.

mod common;

use common::rig::Rig;
use serde_json::{Value, json};

type V3 = [f64; 3];

fn plate() -> Rig {
    let mut rig = Rig::empty();
    rig.ok("param.set", json!({"name": "w", "expression": 60}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": 40, "c": 10}),
    );
    rig
}

fn points(m: &Value) -> Vec<V3> {
    serde_json::from_value(m["points"].clone()).unwrap()
}

fn tris(m: &Value) -> Vec<[usize; 3]> {
    serde_json::from_value(m["triangle_indices"].clone()).unwrap()
}

fn closed_and_oriented(t: &[[usize; 3]]) -> bool {
    use std::collections::HashMap;
    let mut uses: HashMap<(usize, usize), i32> = HashMap::new();
    for x in t {
        for k in 0..3 {
            *uses.entry((x[k], x[(k + 1) % 3])).or_default() += 1;
        }
    }
    uses.iter()
        .all(|(&(a, b), &n)| n == 1 && uses.get(&(b, a)) == Some(&1))
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The distance from `p` to the segment or triangle nearest to it on the mesh, by brute force
/// over the triangles near it (their box within `reach`).
fn to_mesh(p: V3, pts: &[V3], t: &[[usize; 3]], reach: f64) -> f64 {
    let mut best = f64::MAX;
    for x in t {
        let c = x.map(|i| pts[i]);
        if (0..3).any(|d| {
            let lo = c[0][d].min(c[1][d]).min(c[2][d]);
            let hi = c[0][d].max(c[1][d]).max(c[2][d]);
            p[d] < lo - reach || p[d] > hi + reach
        }) {
            continue;
        }
        // sample the triangle finely: the nearest sample is within a hundredth of its size
        for i in 0..=20 {
            for j in 0..=(20 - i) {
                let (u, v) = (f64::from(i) / 20.0, f64::from(j) / 20.0);
                let q: V3 = std::array::from_fn(|d| {
                    c[0][d] + u * (c[1][d] - c[0][d]) + v * (c[2][d] - c[0][d])
                });
                let e = sub(p, q);
                best = best.min(dot(e, e).sqrt());
            }
        }
    }
    best
}

#[test]
fn a_voxel_remesh_keeps_the_shape_and_the_layers_and_gives_a_closed_even_skin() {
    let mut rig = plate();
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 12}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "dents"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 12, "depth": 4}),
    );
    let before = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    let v0 = before["volume"].as_f64().unwrap();
    assert!(v0 > 24_100.0, "{v0}");
    let r = rig.ok("sculpt.voxel_remesh", json!({"resolution": 40}));
    // 40 voxels along the 60 mm plate: 1.5 mm
    let h = r["voxel_mm"].as_f64().unwrap();
    assert!((h - 1.5).abs() < 1e-9, "{h}");
    assert_eq!(r["layers"].as_array().unwrap().len(), 1, "{r}");
    let after = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    let (p1, t1) = (points(&after), tris(&after));
    assert!(closed_and_oriented(&t1), "the new skin is not closed");
    // the shape is kept: the volume within 3 %, the new points within a voxel of the old shape
    // and the old points within two voxels of the new one
    let v1 = after["volume"].as_f64().unwrap();
    assert!((v1 - v0).abs() < 0.03 * v0, "{v1} against {v0}");
    let (p0, t0) = (points(&before), tris(&before));
    for p in p1.iter().step_by(11) {
        let d = to_mesh(*p, &p0, &t0, 3.0 * h);
        assert!(d < h, "{p:?} is {d} from the old shape");
    }
    for p in p0.iter().step_by(5) {
        let d = to_mesh(*p, &p1, &t1, 3.0 * h);
        assert!(d < 2.0 * h, "{p:?} is {d} from the new shape");
    }
    // even: no edge longer than twice the body diagonal of a voxel
    let longest = t1
        .iter()
        .flat_map(|x| (0..3).map(move |k| (x[k], x[(k + 1) % 3])))
        .map(|(a, b)| dot(sub(p1[a], p1[b]), sub(p1[a], p1[b])).sqrt())
        .fold(0.0, f64::max);
    assert!(longest < 2.0 * 3f64.sqrt() * h, "{longest}");
    // the bump is still on the dents layer: hidden, the skin is the bare plate again
    rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "dents", "visible": false}),
    );
    let bare = rig.ok("sculpt.mesh", json!({}));
    let vb = bare["volume"].as_f64().unwrap();
    assert!((vb - 24_000.0).abs() < 0.03 * 24_000.0, "{vb}");
    rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "dents", "visible": true}),
    );
    // one Undo takes the old skin back, to the bit
    assert_eq!(rig.s.undo().unwrap(), "sculpt.layer_set_visible");
    assert_eq!(rig.s.undo().unwrap(), "sculpt.layer_set_visible");
    assert_eq!(rig.s.undo().unwrap(), "sculpt.voxel_remesh");
    let back = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    assert_eq!(back["points"], before["points"]);
}

#[test]
fn the_remeshed_skin_still_follows_the_body() {
    let mut rig = plate();
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 12}),
    );
    rig.ok("sculpt.voxel_remesh", json!({"resolution": 30}));
    let m0 = rig.ok("sculpt.mesh", json!({}));
    let x0 = m0["bbox"]["max"][0].as_f64().unwrap();
    assert!((x0 - 60.0).abs() < 0.1, "{x0}");
    // 60 to 90 wide: the skin goes with the face it is anchored to
    rig.ok("param.set", json!({"name": "w", "expression": 90}));
    let m1 = rig.ok("sculpt.mesh", json!({}));
    let x1 = m1["bbox"]["max"][0].as_f64().unwrap();
    assert!((x1 - 90.0).abs() < 0.1, "{x1}");
    let v1 = m1["volume"].as_f64().unwrap();
    assert!((v1 - 36_000.0).abs() < 0.03 * 36_000.0, "{v1}");
}

#[test]
fn a_sculpt_on_a_box_frame_is_told_to_use_remesh() {
    let mut rig = Rig::empty();
    rig.ok(
        "sculpt.create",
        json!({"name": "b", "shape": "box", "width": 20, "depth": 20, "height": 20, "resolution": 8}),
    );
    let e = rig.err("sculpt.voxel_remesh", json!({}));
    assert_eq!(e["code"], "not_on_body", "{e}");
}

#[test]
fn a_resolution_out_of_range_is_refused() {
    let mut rig = plate();
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 8}),
    );
    let e = rig.err("sculpt.voxel_remesh", json!({"resolution": 3}));
    assert_eq!(e["code"], "invalid_input");
    let e = rig.err("sculpt.voxel_remesh", json!({"resolution": 500}));
    assert_eq!(e["code"], "invalid_input");
}
