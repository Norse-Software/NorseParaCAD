#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The brushes (F14.2): draw, smooth, pinch, inflate, flatten and grab, fall-off curves and
//! strength, masks and symmetry. Every expectation is worked out here from the skin of a box
//! 40 x 40 x 20 with 2 mm cells (the top face is a regular grid), not taken from the code.

mod cmd_common;

use cmd_common::{Rig, close, num};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type V3 = [f64; 3];

fn cube() -> Rig {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "cube", "shape": "box", "width": 40, "depth": 40, "height": 20, "resolution": 20}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    rig
}

fn mesh(rig: &mut Rig) -> Value {
    rig.ok("sculpt.mesh", json!({"include_mesh": true}))
}

fn points(m: &Value) -> Vec<V3> {
    serde_json::from_value(m["points"].clone()).unwrap()
}

fn triangles(m: &Value) -> Vec<[usize; 3]> {
    serde_json::from_value(m["triangle_indices"].clone()).unwrap()
}

/// The vertices of the top face away from its rim, by (x, y) in hundredths of a millimetre.
fn top(m: &Value) -> BTreeMap<(i64, i64), V3> {
    top_within(m, 39.5)
}

/// The same for a box up to `xmax` wide (the rim excluded).
fn top_within(m: &Value, xmax: f64) -> BTreeMap<(i64, i64), V3> {
    points(m)
        .into_iter()
        .filter(|p| p[2] > 10.0 && p[0] > 0.5 && p[0] < xmax && p[1] > 0.5 && p[1] < 39.5)
        .map(|p| {
            (
                ((p[0] * 100.0).round() as i64, (p[1] * 100.0).round() as i64),
                p,
            )
        })
        .collect()
}

fn dist2(a: V3, b: V3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn smooth(t: f64) -> f64 {
    (1.0 - t * t).powi(2)
}

#[test]
fn the_fall_off_curves_and_the_strength_shape_the_lift_as_their_formulas_say() {
    type Curve = fn(f64) -> f64;
    let curves: [(&str, Curve); 4] = [
        ("smooth", smooth),
        ("linear", |t| 1.0 - t),
        ("sharp", |t| (1.0 - t).powi(2)),
        ("constant", |_| 1.0),
    ];
    for (name, f) in curves {
        for strength in [1.0, 0.5] {
            let mut rig = cube();
            let r = 10.0;
            rig.ok(
                "sculpt.stroke",
                json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": r, "depth": 2,
                       "brush": {"kind": "draw", "falloff": name, "strength": strength}}),
            );
            let m = mesh(&mut rig);
            let mut moved = 0;
            for p in top(&m).values() {
                let d = ((p[0] - 20.0).powi(2) + (p[1] - 20.0).powi(2)).sqrt();
                let want = if d < r {
                    2.0 * strength * f(d / r)
                } else {
                    0.0
                };
                close(p[2] - 20.0, want, 1e-9, &format!("{name} at {d}"));
                moved += usize::from(want > 0.0);
            }
            assert!(moved > 50, "{name}: the brush touched {moved} points");
        }
    }
}

#[test]
fn the_default_brush_is_the_draw_brush_it_always_was() {
    let mut a = cube();
    let mut b = cube();
    a.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.3, 0.6, 1], "radius": 7, "depth": -1.5}),
    );
    b.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.3, 0.6, 1], "radius": 7, "depth": -1.5,
               "brush": {"kind": "draw", "falloff": "smooth", "strength": 1}}),
    );
    assert_eq!(mesh(&mut a)["points"], mesh(&mut b)["points"]);
}

#[test]
fn a_mask_of_zero_gives_no_change_and_half_gives_half() {
    let mut rig = cube();
    let v0 = rig.volume();
    let before = mesh(&mut rig)["points"].clone();
    let m = rig.ok("sculpt.mask_set", json!({"layer": "a", "action": "set"}));
    assert_eq!(m["mask_max"], json!(0.0));
    assert!(m["masked"].as_u64().unwrap() > 1000);
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 10, "depth": 3}),
    );
    assert_eq!(s["stroke"]["affected_anchors"], json!(0));
    assert_eq!(rig.volume().to_bits(), v0.to_bits());
    assert_eq!(mesh(&mut rig)["points"], before);
    // every brush respects it
    for kind in ["smooth", "pinch", "inflate", "flatten"] {
        rig.ok(
            "sculpt.stroke",
            json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 10, "depth": 3, "brush": {"kind": kind}}),
        );
    }
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 10, "brush": {"kind": "grab"}, "drag": [1, 1, 1]}),
    );
    assert_eq!(mesh(&mut rig)["points"], before);
    // a mask of one half everywhere halves the lift
    rig.ok(
        "sculpt.mask_set",
        json!({"layer": "a", "action": "set", "value": 0.5}),
    );
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 10, "depth": 2}),
    );
    for p in top(&mesh(&mut rig)).values() {
        let d = ((p[0] - 20.0).powi(2) + (p[1] - 20.0).powi(2)).sqrt();
        let want = if d < 10.0 {
            0.5 * 2.0 * smooth(d / 10.0)
        } else {
            0.0
        };
        close(p[2] - 20.0, want, 1e-9, "half mask");
    }
    // cleared, the mask is gone
    let c = rig.ok("sculpt.mask_set", json!({"layer": "a", "action": "clear"}));
    assert_eq!(c["masked"], json!(0));
}

#[test]
fn a_masked_ball_protects_its_points_and_an_inverted_mask_swaps_places() {
    let mut rig = cube();
    rig.ok(
        "sculpt.mask_set",
        json!({"layer": "a", "action": "set", "point": [20, 20, 20], "radius": 5, "value": 0}),
    );
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 20, 20], "radius": 10, "depth": 2}),
    );
    let m = mesh(&mut rig);
    let mut protected = 0;
    let mut free = 0;
    for p in top(&m).values() {
        let d = ((p[0] - 20.0).powi(2) + (p[1] - 20.0).powi(2)).sqrt();
        if d < 5.0 {
            close(p[2], 20.0, 1e-12, "inside the masked ball");
            protected += 1;
        } else if d < 10.0 {
            close(
                p[2] - 20.0,
                2.0 * smooth(d / 10.0),
                1e-9,
                "outside the ball",
            );
            free += 1;
        }
    }
    assert!(protected > 10 && free > 30, "{protected} {free}");
    // inverted, the ball is free and the rest is protected
    rig.ok("sculpt.layer_add", json!({"name": "b"}));
    rig.ok(
        "sculpt.mask_set",
        json!({"layer": "b", "action": "set", "point": [20, 20, 20], "radius": 5, "value": 0}),
    );
    rig.ok("sculpt.mask_set", json!({"layer": "b", "action": "invert"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "b", "at_point": [20, 20, 20], "radius": 10, "depth": 1}),
    );
    let m2 = mesh(&mut rig);
    for (k, p) in top(&m2) {
        let q = top(&m)[&k];
        let d = ((p[0] - 20.0).powi(2) + (p[1] - 20.0).powi(2)).sqrt();
        let extra = p[2] - q[2];
        if d < 5.0 {
            close(
                extra,
                smooth(d / 10.0),
                1e-9,
                "free inside after the inversion",
            );
        } else {
            close(extra, 0.0, 1e-12, "protected outside after the inversion");
        }
    }
}

#[test]
fn mirror_symmetry_makes_the_stroke_at_the_mirror_image_too() {
    let mut rig = cube();
    let one = {
        let mut single = cube();
        single.ok(
            "sculpt.stroke",
            json!({"layer": "a", "centre": [0.25, 0.4, 1], "radius": 6, "depth": 2}),
        );
        single.volume()
    };
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.25, 0.4, 1], "radius": 6, "depth": 2,
               "symmetry": {"mirror": ["x"]}}),
    );
    assert_eq!(s["stroke"]["instances"], json!(2));
    let m = mesh(&mut rig);
    let t = top(&m);
    let mut lifted = 0;
    for ((x, y), p) in &t {
        // the point at the mirrored x has the same lift
        let q = t[&(4000 - x, *y)];
        close(p[2], q[2], 1e-9, "mirrored lift");
        // and the lift is the formula at either centre
        let (c1, c2) = ([10.0, 16.0], [30.0, 16.0]);
        let f = |c: [f64; 2]| {
            let d = ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2)).sqrt();
            if d < 6.0 { 2.0 * smooth(d / 6.0) } else { 0.0 }
        };
        close(p[2] - 20.0, f(c1) + f(c2), 1e-9, "sum of both strokes");
        lifted += usize::from(p[2] > 20.0 + 1e-9);
    }
    assert!(lifted > 40);
    close(
        rig.volume() - 32000.0,
        2.0 * (one - 32000.0),
        1e-6,
        "twice the volume",
    );
    // x and y together: four strokes; a stroke on the plane of symmetry is made once
    let mut four = cube();
    let s = four.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.25, 0.4, 1], "radius": 6, "depth": 2,
               "symmetry": {"mirror": ["x", "y"]}}),
    );
    assert_eq!(s["stroke"]["instances"], json!(4));
    close(
        four.volume() - 32000.0,
        4.0 * (one - 32000.0),
        1e-6,
        "four times",
    );
    let mut on_plane = cube();
    let s = on_plane.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.4, 1], "radius": 6, "depth": 2,
               "symmetry": {"mirror": ["x"]}}),
    );
    assert_eq!(s["stroke"]["instances"], json!(1));
    let mut plain = cube();
    plain.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.4, 1], "radius": 6, "depth": 2}),
    );
    assert_eq!(on_plane.volume().to_bits(), plain.volume().to_bits());
}

#[test]
fn radial_symmetry_turns_the_stroke_about_the_middle_of_the_frame() {
    let mut rig = cube();
    // centre (30, 20): the turns by 90 degrees about (20, 20) are (20, 30), (10, 20), (20, 10)
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [30, 20, 20], "radius": 4, "depth": 2,
               "symmetry": {"radial": 4}}),
    );
    assert_eq!(s["stroke"]["instances"], json!(4));
    let t = top(&mesh(&mut rig));
    for p in t.values() {
        let f = |c: [f64; 2]| {
            let d = ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2)).sqrt();
            if d < 4.0 { 2.0 * smooth(d / 4.0) } else { 0.0 }
        };
        let want: f64 = [[30.0, 20.0], [20.0, 30.0], [10.0, 20.0], [20.0, 10.0]]
            .into_iter()
            .map(f)
            .sum();
        close(p[2] - 20.0, want, 1e-9, "four turns");
    }
    // a stroke on the axis is one stroke
    let mut axis = cube();
    let s = axis.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 20, 20], "radius": 4, "depth": 2,
               "symmetry": {"radial": 6}}),
    );
    assert_eq!(s["stroke"]["instances"], json!(1));
    // about the x axis the top turns into the front: three turns of 120 degrees from the top
    let mut xs = cube();
    let s = xs.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 20, 20], "radius": 4, "depth": 2,
               "symmetry": {"radial": 4, "radial_axis": "x"}}),
    );
    assert_eq!(s["stroke"]["instances"], json!(4));
}

#[test]
fn smooth_reduces_the_roughness_of_the_layer() {
    let mut rig = cube();
    // a rough layer: bumps and dents of different sizes
    for (c, r, d) in [
        ([0.3, 0.3], 4.0, 2.0),
        ([0.45, 0.35], 3.0, -1.5),
        ([0.6, 0.5], 5.0, 2.5),
        ([0.5, 0.65], 3.0, -2.0),
        ([0.35, 0.55], 4.0, 1.5),
    ] {
        rig.ok(
            "sculpt.stroke",
            json!({"layer": "a", "centre": [c[0], c[1], 1], "radius": r, "depth": d}),
        );
    }
    // roughness: the sum of the squared height differences over neighbouring grid points
    let rough = |m: &Value| {
        let t = top(m);
        let mut sum = 0.0;
        for ((x, y), p) in &t {
            for (dx, dy) in [(200, 0), (0, 200)] {
                if let Some(q) = t.get(&(x + dx, y + dy)) {
                    sum += (p[2] - q[2]).powi(2);
                }
            }
        }
        sum
    };
    let r0 = rough(&mesh(&mut rig));
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 30, "brush": {"kind": "smooth", "strength": 0.6}}),
    );
    assert!(s["stroke"]["affected_anchors"].as_u64().unwrap() > 50);
    let r1 = rough(&mesh(&mut rig));
    assert!(r1 < 0.75 * r0, "{r1} against {r0}");
    // again and again: smoother and smoother, never rougher
    let mut last = r1;
    for _ in 0..3 {
        rig.ok(
            "sculpt.stroke",
            json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 30, "brush": {"kind": "smooth", "strength": 0.6}}),
        );
        let r = rough(&mesh(&mut rig));
        assert!(r < last, "{r} is not below {last}");
        last = r;
    }
    // a smooth stroke is no replayable stroke: the history keeps the five draws
    let l = rig.ok("sculpt.list", json!({}));
    assert_eq!(l["sculpts"][0]["layers"][0]["strokes"], json!(5));
    // smoothing a flat face away from its edges changes nothing (a brush of 30 reaches the hard
    // edges of the top, 20 from its middle, and since wave 8 a smooth rounds those: see
    // `w8_edges.rs`)
    let mut flat = cube();
    let v = flat.volume();
    let s = flat.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 15, "brush": {"kind": "smooth"}}),
    );
    assert_eq!(s["stroke"]["affected_anchors"], json!(0));
    assert_eq!(flat.volume().to_bits(), v.to_bits());
}

/// The area weighted normal of each vertex of a triangle mesh.
fn vertex_normals(pts: &[V3], tris: &[[usize; 3]]) -> Vec<V3> {
    let mut sum = vec![[0.0; 3]; pts.len()];
    for t in tris {
        let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
        let (u, v) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        for &i in t {
            for k in 0..3 {
                sum[i][k] += n[k];
            }
        }
    }
    sum.into_iter()
        .map(|s| {
            let l = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
            [s[0] / l, s[1] / l, s[2] / l]
        })
        .collect()
}

#[test]
fn inflate_moves_points_along_the_normals_of_the_shape_as_it_is_blended_to_the_area_normal() {
    let mut rig = cube();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 8, "depth": 3}),
    );
    let before = mesh(&mut rig);
    let (p0, t0) = (points(&before), triangles(&before));
    let normals = vertex_normals(&p0, &t0);
    let centre = [20.0, 20.0, 20.0];
    // F14.4a: the direction is the own normal at the rim and the average normal under the brush
    // (weighted by the fall-off) at the centre, blended by the fall-off, as a unit vector
    let weight_of = |a: &V3| {
        let d = ((a[0] - centre[0]).powi(2) + (a[1] - centre[1]).powi(2)).sqrt();
        if a[2] > 10.0 && d < 8.0 {
            smooth(d / 8.0)
        } else {
            0.0
        }
    };
    let mut sum = [0.0; 3];
    for (a, n) in p0.iter().zip(&normals) {
        for c in 0..3 {
            sum[c] += weight_of(a) * n[c];
        }
    }
    let l = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
    let area = [sum[0] / l, sum[1] / l, sum[2] / l];
    let direction = |k: usize| {
        let w = weight_of(&p0[k]);
        let m: Vec<f64> = (0..3)
            .map(|c| (1.0 - w) * normals[k][c] + w * area[c])
            .collect();
        let l = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
        [m[0] / l, m[1] / l, m[2] / l]
    };
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 8, "depth": 1,
               "brush": {"kind": "inflate"}}),
    );
    let after = mesh(&mut rig);
    let p1 = points(&after);
    let mut tilted = 0;
    let mut moved = 0;
    for (k, (a, b)) in p0.iter().zip(&p1).enumerate() {
        // the distance to the brush centre is measured on the bare frame: the top face at z = 20
        let d = ((a[0] - centre[0]).powi(2) + (a[1] - centre[1]).powi(2)).sqrt();
        let on_top = a[2] > 10.0;
        let want = if on_top && d < 8.0 {
            smooth(d / 8.0)
        } else {
            0.0
        };
        let dir = direction(k);
        for c in 0..3 {
            close(b[c] - a[c], want * dir[c], 1e-9, "along the blended normal");
        }
        if want > 0.0 {
            moved += 1;
            // on the slope of the bump the normal leans: the push has a sideways part
            if dir[0].abs() + dir[1].abs() > 0.05 {
                tilted += 1;
            }
        }
    }
    assert!(
        moved > 20 && tilted > 10,
        "{moved} moved, {tilted} on the slope"
    );
    // draw would have pushed straight up
    let mut up = cube();
    up.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 8, "depth": 3}),
    );
    up.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 8, "depth": 1}),
    );
    let straight = points(&mesh(&mut up));
    assert!(straight.iter().zip(&p1).any(|(s, i)| dist2(*s, *i) > 0.05));
}

#[test]
fn inflate_on_a_sphere_moves_points_out_along_the_radius() {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 10, "resolution": 24}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    let before = points(&mesh(&mut rig));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [0, 0, 10], "radius": 6, "depth": 1.5,
               "brush": {"kind": "inflate", "falloff": "linear"}}),
    );
    let after = points(&mesh(&mut rig));
    let mut moved = 0;
    for (a, b) in before.iter().zip(&after) {
        let step = dist2(*a, *b);
        if step < 1e-12 {
            continue;
        }
        moved += 1;
        // along the radius to within the angle between a faceted normal and the true one
        let r = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        let cos = ((b[0] - a[0]) * a[0] + (b[1] - a[1]) * a[1] + (b[2] - a[2]) * a[2]) / (step * r);
        assert!(cos > 0.97, "the push leans {cos}");
        let d = dist2(*a, [0.0, 0.0, 10.0]);
        assert!(step <= 1.5 + 1e-9 && d < 6.0 + 1e-9);
    }
    assert!(moved > 10);
    assert!(
        rig.volume() > 4.0 / 3.0 * std::f64::consts::PI * 1000.0 * 0.99,
        "inflating adds volume"
    );
}

#[test]
fn flatten_moves_points_towards_the_average_plane_under_the_brush() {
    let mut rig = cube();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 8, "depth": 3}),
    );
    let m0 = mesh(&mut rig);
    let before = top(&m0);
    let (r, strength) = (12.0, 0.8);
    let w = |p: &V3| {
        let d = ((p[0] - 20.0).powi(2) + (p[1] - 20.0).powi(2)).sqrt();
        if d < r { smooth(d / r) * strength } else { 0.0 }
    };
    // F18 (BUG-03): a point takes part in the plane by how well its normal agrees with the one in
    // the middle of the brush (the square of the cosine), so the slope of the bump counts for less
    // than the flat round it. The normals are those of the skin: the triangle normals, weighted by
    // area, at each point.
    let pts = points(&m0);
    let mut normal = vec![[0.0; 3]; pts.len()];
    for t in triangles(&m0) {
        let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
        let (u, v) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        for i in t {
            for k in 0..3 {
                normal[i][k] += n[k];
            }
        }
    }
    let unit = |n: V3| {
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        [n[0] / l, n[1] / l, n[2] / l]
    };
    let at_xy = |p: &V3| {
        let k = pts.iter().position(|q| dist2(*q, *p) < 1e-9).unwrap();
        unit(normal[k])
    };
    // the middle of the brush: the point under its centre, the top of the bump
    let middle = at_xy(before.get(&(2000, 2000)).unwrap());
    let share = |p: &V3| {
        let agree = {
            let n = at_xy(p);
            (n[0] * middle[0] + n[1] * middle[1] + n[2] * middle[2])
                .max(0.0)
                .powi(2)
        };
        (w(p) / strength) * agree
    };
    // the plane: the mean height with these shares (the bump is level about its middle, so the
    // plane is level too)
    let (mut sw, mut sz) = (0.0, 0.0);
    for p in before.values() {
        sw += share(p);
        sz += share(p) * p[2];
    }
    let mean = sz / sw;
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": r,
               "brush": {"kind": "flatten", "strength": strength}}),
    );
    let after = top(&mesh(&mut rig));
    let mut closer = 0;
    for (k, p) in &before {
        let q = after[k];
        let want = p[2] - share(p) * strength * (p[2] - mean);
        close(q[2], want, 1e-6, "towards the plane");
        closer += usize::from((q[2] - mean).abs() < (p[2] - mean).abs() - 1e-9);
    }
    assert!(closer > 50);
    let spread = |t: &BTreeMap<(i64, i64), V3>| {
        let zs: Vec<f64> = t.values().map(|p| p[2]).collect();
        zs.iter().cloned().fold(f64::MIN, f64::max) - zs.iter().cloned().fold(f64::MAX, f64::min)
    };
    assert!(spread(&after) < spread(&before));
}

#[test]
fn pinch_pulls_points_along_the_surface_towards_the_centre_and_grab_drags() {
    let mut rig = cube();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 10,
               "brush": {"kind": "pinch", "falloff": "linear", "strength": 0.5}}),
    );
    let m = top(&mesh(&mut rig));
    // a pinch stays in the surface of the top face
    assert!(m.len() > 100);
    for p in m.values() {
        close(p[2], 20.0, 1e-9, "a pinch stays in the surface");
    }
    // exact: every grid point g (multiples of 2) lands at centre + (g - centre) * (1 - w)
    let mut checked = 0;
    for i in 1..20 {
        for j in 1..20 {
            let g = [2.0 * i as f64, 2.0 * j as f64];
            let d = ((g[0] - 20.0).powi(2) + (g[1] - 20.0).powi(2)).sqrt();
            if d >= 10.0 {
                continue;
            }
            let w = 0.5 * (1.0 - d / 10.0);
            let want = [
                20.0 + (g[0] - 20.0) * (1.0 - w),
                20.0 + (g[1] - 20.0) * (1.0 - w),
            ];
            let found = m
                .values()
                .any(|p| (p[0] - want[0]).abs() < 1e-9 && (p[1] - want[1]).abs() < 1e-9);
            assert!(found, "{g:?} should have moved to {want:?}");
            checked += 1;
        }
    }
    assert!(checked > 60);

    // grab: the drag times the fall-off, and no depth
    let mut rig = cube();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 10, "drag": [3, -1, 0],
               "brush": {"kind": "grab"}}),
    );
    let m = top(&mesh(&mut rig));
    for i in 1..20 {
        for j in 1..20 {
            let g = [2.0 * i as f64, 2.0 * j as f64];
            let d = ((g[0] - 20.0).powi(2) + (g[1] - 20.0).powi(2)).sqrt();
            if d >= 10.0 {
                continue;
            }
            let w = smooth(d / 10.0);
            let want = [g[0] + 3.0 * w, g[1] - 1.0 * w];
            assert!(
                m.values().any(|p| (p[0] - want[0]).abs() < 1e-9
                    && (p[1] - want[1]).abs() < 1e-9
                    && (p[2] - 20.0).abs() < 1e-9),
                "{g:?} should have moved to {want:?}"
            );
        }
    }
}

#[test]
fn the_new_brushes_follow_the_frame_in_every_stretch_mode() {
    // an inflate (baked) in a keep_depth layer keeps its 1 mm when the box becomes twice as wide
    let mut rig = cube();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 8, "depth": 1,
               "brush": {"kind": "inflate"}}),
    );
    let before = top(&mesh(&mut rig));
    rig.ok("sculpt.resize_frame", json!({"width": 80}));
    let after = top_within(&mesh(&mut rig), 79.5);
    let mut n = 0;
    for ((x, y), p) in &before {
        let q = after[&(x * 2, *y)];
        close(q[2], p[2], 1e-9, "the lift keeps its depth");
        n += 1;
    }
    assert!(n > 100);
    // in a keep_proportions layer a smoothed bump grows with the height, not the width
    let mut rig = cube();
    rig.ok(
        "sculpt.layer_add",
        json!({"name": "p", "mode": "keep_proportions"}),
    );
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "p", "centre": [0.5, 0.5, 1], "radius": 8, "depth": 2}),
    );
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "p", "centre": [0.5, 0.5, 1], "radius": 12, "brush": {"kind": "smooth"}}),
    );
    let before = top(&mesh(&mut rig));
    rig.ok("sculpt.resize_frame", json!({"height": 40}));
    let after = top(&mesh(&mut rig));
    for ((x, y), p) in &before {
        let q = after[&(*x, *y)];
        // the box is 20 higher: the top is at 40, and the lift (a fraction of the height) doubled
        close(
            q[2] - 40.0,
            2.0 * (p[2] - 20.0),
            1e-9,
            "the lift grew with the height",
        );
    }
}

#[test]
fn a_retarget_after_new_brushes_changes_nothing_on_an_unchanged_frame() {
    let mut rig = cube();
    for body in [
        json!({"layer": "a", "centre": [0.3, 0.5, 1], "radius": 8, "depth": 2}),
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 9, "brush": {"kind": "pinch"}}),
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 14, "brush": {"kind": "smooth", "strength": 0.7}}),
        json!({"layer": "a", "centre": [0.6, 0.5, 1], "radius": 8, "depth": 1, "brush": {"kind": "inflate"}}),
        json!({"layer": "a", "centre": [0.5, 0.4, 1], "radius": 9, "drag": [1, 1, 0], "brush": {"kind": "grab"}}),
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 9, "brush": {"kind": "flatten"}}),
    ] {
        rig.ok("sculpt.stroke", body);
    }
    let before = points(&mesh(&mut rig));
    rig.ok("sculpt.retarget", json!({}));
    let after = points(&mesh(&mut rig));
    for (a, b) in before.iter().zip(&after) {
        assert!(dist2(*a, *b) < 1e-9, "{a:?} {b:?}");
    }
    // only the three stroke kinds that depend on the frame alone are kept as strokes
    let l = rig.ok("sculpt.list", json!({}));
    assert_eq!(l["sculpts"][0]["layers"][0]["strokes"], json!(3));
}

#[test]
fn undo_takes_a_brush_stroke_and_a_mask_back_and_the_file_keeps_them() {
    let mut rig = cube();
    let v0 = rig.volume();
    rig.ok(
        "sculpt.mask_set",
        json!({"layer": "a", "action": "set", "point": [20, 20, 20], "radius": 3}),
    );
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 9, "depth": 2,
               "brush": {"falloff": "sharp"}, "symmetry": {"mirror": ["y"]}}),
    );
    let v1 = rig.volume();
    let m1 = mesh(&mut rig)["points"].clone();
    assert!(v1 > v0);
    assert_eq!(rig.undo(), "sculpt.stroke");
    assert_eq!(rig.volume().to_bits(), v0.to_bits());
    assert_eq!(rig.undo(), "sculpt.mask_set");
    let l = rig.ok("sculpt.list", json!({}));
    assert!(l["sculpts"][0]["layers"][0].get("masked").is_none());
    rig.redo();
    rig.redo();
    assert_eq!(mesh(&mut rig)["points"], m1);
    // saved and opened again, to the bit, with the mask still protecting its ball
    let dir = cmd_common::scratch("brushes");
    rig.s.project_dir = Some(dir.clone());
    rig.ok("document.save", json!({"path": "b.sforge"}));
    let mut other = Rig::new();
    other.s.project_dir = Some(dir.clone());
    other.ok("document.open", json!({"path": "b.sforge"}));
    assert_eq!(mesh(&mut other)["points"], m1);
    assert_eq!(
        other.ok("sculpt.list", json!({}))["sculpts"][0]["layers"][0]["masked"],
        rig.ok("sculpt.list", json!({}))["sculpts"][0]["layers"][0]["masked"]
    );
    // the mask still protects its ball: a stroke on the centre does nothing there
    let before = top(&mesh(&mut other));
    other.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 20, 20], "radius": 3, "depth": 5}),
    );
    let after = top(&mesh(&mut other));
    assert_eq!(before, after);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_brush_input_is_refused_and_changes_nothing() {
    let mut rig = cube();
    let steps = rig.s.history().0.len();
    let stroke = |extra: Value| {
        let mut v = json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 5});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        v
    };
    // draw and inflate need a depth, grab needs a drag
    rig.err("sculpt.stroke", stroke(json!({})));
    rig.err(
        "sculpt.stroke",
        stroke(json!({"brush": {"kind": "inflate"}})),
    );
    rig.err("sculpt.stroke", stroke(json!({"brush": {"kind": "grab"}})));
    // a drag has no meaning for the others
    rig.err(
        "sculpt.stroke",
        stroke(json!({"brush": {"kind": "smooth"}, "drag": [1, 0, 0]})),
    );
    // strength and radial out of range, unknown names
    rig.err(
        "sculpt.stroke",
        stroke(json!({"depth": 1, "brush": {"strength": 1.5}})),
    );
    rig.err(
        "sculpt.stroke",
        stroke(json!({"depth": 1, "brush": {"strength": -0.1}})),
    );
    rig.err(
        "sculpt.stroke",
        stroke(json!({"depth": 1, "symmetry": {"radial": 100}})),
    );
    rig.err(
        "sculpt.stroke",
        stroke(json!({"depth": 1, "symmetry": {"mirror": ["w"]}})),
    );
    rig.err(
        "sculpt.stroke",
        stroke(json!({"depth": 1, "brush": {"kind": "melt"}})),
    );
    rig.err(
        "sculpt.stroke",
        stroke(json!({"depth": 1, "brush": {"falloff": "wavy"}})),
    );
    // two ways to say where
    rig.err(
        "sculpt.stroke",
        stroke(json!({"depth": 1, "point": [1, 1, 20], "at_point": [2, 2, 20]})),
    );
    // masks
    rig.err(
        "sculpt.mask_set",
        json!({"layer": "a", "action": "set", "value": 2}),
    );
    rig.err(
        "sculpt.mask_set",
        json!({"layer": "a", "action": "set", "radius": 3}),
    );
    rig.err(
        "sculpt.mask_set",
        json!({"layer": "nope", "action": "clear"}),
    );
    assert_eq!(rig.s.history().0.len(), steps);
    let _ = num(&json!(1));
}

#[test]
fn a_document_from_before_the_brushes_loads_its_strokes_as_full_strength_draws() {
    use sf_sculpt::{BoxFrame, Document, FrameSpec};
    let mut d = Document::new(FrameSpec::Box(BoxFrame::new(40.0, 40.0, 20.0)), 20);
    d.layers.push(sf_sculpt::Layer::new(
        "a",
        sf_sculpt::StretchMode::AbsoluteDepth,
    ));
    let skin = d.skin();
    let frame = d.frame;
    d.layers[0].stroke(
        &skin,
        &frame,
        sf_sculpt::Brush {
            centre: [20.0, 20.0, 20.0],
            radius: 8.0,
            depth: 2.0,
        },
    );
    let shown = d.evaluate();
    // the old file had no kind, fall-off or strength in a stroke
    let mut v: Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    for s in v["layers"][0]["strokes"].as_array_mut().unwrap() {
        let o = s.as_object_mut().unwrap();
        for key in ["kind", "falloff", "strength"] {
            assert!(o.remove(key).is_some(), "a stroke says its {key}");
        }
    }
    assert!(
        v["layers"][0].get("mask").is_none(),
        "no mask, none written"
    );
    assert!(v.get("brep").is_none() && v.get("rest").is_none());
    let mut old = Document::from_json(&v.to_string()).unwrap();
    assert_eq!(old.evaluate(), shown);
    // and a replay on the same frame gives the same shape
    let skin = old.skin();
    let frame = old.frame;
    old.layers[0].retarget(&skin, &frame, &sf_sculpt::Region::All);
    for (a, b) in old.evaluate().iter().zip(&shown) {
        assert!(dist2(*a, *b) < 1e-9);
    }
}
