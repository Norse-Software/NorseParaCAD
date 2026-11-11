#![allow(clippy::unwrap_used, clippy::expect_used)]
//! F14.4a: (1) the inflate brush has a smooth centre: one stroke lifts the middle by exactly
//! `depth` and falls off monotonically, and inflating a bowl does not crush its middle into a
//! point (the points of a concave shape pushed along their own normals run together); (2) the
//! heat map of a face stretched in one direction is the same at every point of the face and is
//! the stretch (the first version took the worst *edge* at each point, and points whose triangles
//! had no edge along the stretch came out lower, which made stripes). Expectations are worked
//! out here.

mod cmd_common;

use cmd_common::{Rig, close};
use serde_json::{Value, json};

type V3 = [f64; 3];

fn points(m: &Value) -> Vec<V3> {
    serde_json::from_value(m["points"].clone()).unwrap()
}

fn triangles(m: &Value) -> Vec<[usize; 3]> {
    serde_json::from_value(m["triangle_indices"].clone()).unwrap()
}

fn mesh(rig: &mut Rig) -> Value {
    rig.ok("sculpt.mesh", json!({"include_mesh": true}))
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn smooth(t: f64) -> f64 {
    (1.0 - t * t).powi(2)
}

fn vertex_normals(pts: &[V3], tris: &[[usize; 3]]) -> Vec<V3> {
    let mut sum = vec![[0.0; 3]; pts.len()];
    for t in tris {
        let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
        let (u, v) = (sub(b, a), sub(c, a));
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
            let l = len(s);
            [s[0] / l, s[1] / l, s[2] / l]
        })
        .collect()
}

#[test]
fn one_inflate_stroke_lifts_the_middle_by_depth_and_falls_off_monotonically() {
    // the top face of a box 40 x 40 x 20 with 2 mm cells is a regular grid with a point at the
    // centre of the brush
    let mut rig = Rig::new();
    rig.ok("sculpt.create", json!({"name": "c", "shape": "box", "width": 40, "depth": 40, "height": 20, "resolution": 20}));
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    let before = points(&mesh(&mut rig));
    let (depth, radius) = (3.0, 8.0);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": radius, "depth": depth,
               "brush": {"kind": "inflate"}}),
    );
    let after = points(&mesh(&mut rig));
    let mut row: Vec<(f64, f64)> = Vec::new(); // (distance along x from the centre, lift) at y = 20
    let mut highest: f64 = 0.0;
    for (a, b) in before.iter().zip(&after) {
        if a[2] < 19.999 {
            // not on the top: untouched
            assert_eq!(a, b);
            continue;
        }
        let d = ((a[0] - 20.0).powi(2) + (a[1] - 20.0).powi(2)).sqrt();
        let want = if d < radius {
            depth * smooth(d / radius)
        } else {
            0.0
        };
        let lift = b[2] - a[2];
        close(lift, want, 1e-9, &format!("lift at {d}"));
        close(b[0], a[0], 1e-9, "no sideways push on a flat top");
        highest = highest.max(lift);
        if (a[1] - 20.0).abs() < 1e-9 && a[0] >= 20.0 {
            row.push((a[0] - 20.0, lift));
        }
    }
    // no point higher than depth, and the middle is exactly depth
    assert!(highest <= depth + 1e-12, "{highest}");
    close(highest, depth, 1e-9, "the middle");
    row.sort_by(|x, y| x.0.total_cmp(&y.0));
    assert!(row.len() >= 5, "{row:?}");
    assert!(
        row.windows(2).all(|w| w[1].1 <= w[0].1 + 1e-12),
        "the lift falls off along the radius: {row:?}"
    );
}

#[test]
fn inflating_a_bowl_does_not_crush_its_middle() {
    // a socket cut into a ball (radius 4.2, 1.6 deep) with a dome pushed up in it (radius 2.6,
    // 1.5): the case of the eyes of the small figure
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "h", "shape": "sphere", "radius": 14, "resolution": 80}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    let bare = points(&mesh(&mut rig));
    let n = (0.42f64 * 0.42 + 0.85 * 0.85 + 0.32 * 0.32).sqrt();
    let eye = [14.0 * 0.42 / n, 14.0 * 0.85 / n, 14.0 * 0.32 / n];
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "point": eye, "radius": 4.2, "depth": -1.6}),
    );
    let m0 = mesh(&mut rig);
    let (bowl, tris) = (points(&m0), triangles(&m0));
    let (depth, radius) = (1.5, 2.6);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "point": eye, "radius": radius, "depth": depth,
               "brush": {"kind": "inflate"}}),
    );
    let after = points(&mesh(&mut rig));
    // the weight of a point is worked out from its place on the bare ball
    let weight: Vec<f64> = bare
        .iter()
        .map(|p| {
            let d = len(sub(*p, eye));
            if d < radius { smooth(d / radius) } else { 0.0 }
        })
        .collect();
    // 1. every push has the length depth * weight (a unit direction), so the profile of the
    // pushes is monotone in the distance from the centre and nothing is above depth
    let mut by_distance: Vec<(f64, f64)> = Vec::new();
    for k in 0..bowl.len() {
        let push = len(sub(after[k], bowl[k]));
        close(push, depth * weight[k], 1e-9, "length of the push");
        by_distance.push((len(sub(bare[k], eye)), push));
    }
    by_distance.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(by_distance[0].1 <= depth + 1e-12);
    assert!(
        by_distance.windows(2).all(|w| w[1].1 <= w[0].1 + 1e-9),
        "the push falls off monotonically with the distance"
    );
    assert!(
        by_distance[0].1 > 0.98 * depth,
        "the middle is pushed fully"
    );
    // 2. no edge of the bowl is squeezed much: the shortest ratio of an edge after to before
    // among the points under the brush
    let squeeze = |from: &[V3], to: &[V3]| {
        let mut worst: f64 = f64::MAX;
        for t in &tris {
            for j in 0..3 {
                let (a, b) = (t[j], t[(j + 1) % 3]);
                if weight[a] > 0.0 && weight[b] > 0.0 {
                    worst = worst.min(len(sub(to[a], to[b])) / len(sub(from[a], from[b])));
                }
            }
        }
        worst
    };
    let got = squeeze(&bowl, &after);
    // what pushing every point along its own normal would do, worked out here
    let normals = vertex_normals(&bowl, &tris);
    let own: Vec<V3> = (0..bowl.len())
        .map(|k| [0, 1, 2].map(|c| bowl[k][c] + depth * weight[k] * normals[k][c]))
        .collect();
    let crushed = squeeze(&bowl, &own);
    eprintln!("bowl: own-normal push squeezes the edges to {crushed:.3}, the stroke to {got:.3}");
    assert!(
        crushed < 0.7,
        "the own-normal push would crush the middle to {crushed} of its edge length: the case is a real one"
    );
    assert!(
        got > 0.85,
        "the stroke keeps the edges at {got} of their length"
    );
    // 3. the sideways part of the push is small where the push is large: at most
    // depth * w * (1 - w) * (the lean of the own normal), by the blend of the directions
    for k in 0..bowl.len() {
        let w = weight[k];
        if w == 0.0 {
            continue;
        }
        let push = sub(after[k], bowl[k]);
        let radial = {
            let r = len(bowl[k]);
            [bowl[k][0] / r, bowl[k][1] / r, bowl[k][2] / r]
        };
        let along = push[0] * radial[0] + push[1] * radial[1] + push[2] * radial[2];
        let sideways = (len(push).powi(2) - along * along).max(0.0).sqrt();
        let lean = {
            let c =
                normals[k][0] * radial[0] + normals[k][1] * radial[1] + normals[k][2] * radial[2];
            (1.0 - c * c).max(0.0).sqrt()
        };
        // the blend leans at most (1 - w) times as far as the own normal does; the area normal
        // itself leans a little off the radial here, hence the allowance
        assert!(
            sideways <= depth * w * ((1.0 - w) * lean + 0.12) + 1e-9,
            "sideways {sideways} at weight {w}, lean {lean}"
        );
    }
}

// ------------------------------------------------------------------ the heat map

#[test]
fn a_box_stretched_in_x_is_as_hot_as_the_stretch_over_the_whole_of_a_flat_face() {
    for (stretch, resolution) in [(2.0, 8u32), (1.5, 10), (2.5, 6)] {
        let mut rig = Rig::new();
        rig.ok("sculpt.create", json!({"name": "c", "shape": "box", "width": 40, "depth": 30, "height": 20, "resolution": resolution}));
        rig.ok("sculpt.layer_add", json!({"name": "a"}));
        rig.ok("sculpt.resize_frame", json!({"width": 40.0 * stretch}));
        let h = rig.ok("sculpt.heat", json!({"threshold": 0.5, "limit": 1_000_000}));
        let list = h["above"].as_array().unwrap();
        let width = 40.0 * stretch;
        let mut on_top = 0;
        let mut on_side = 0;
        let mut on_end = 0;
        for e in list {
            let p: Vec<f64> = e["position"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap())
                .collect();
            let r = e["ratio"].as_f64().unwrap();
            let near = |x: f64, to: f64| (x - to).abs() < 1e-9;
            // the faces along x (top, bottom and both long sides) are stretched by `stretch`
            // all over, to the corners and edges; the corners and edges of the end faces too
            let on_long =
                near(p[2], 20.0) || near(p[2], 0.0) || near(p[1], 0.0) || near(p[1], 30.0);
            if on_long {
                close(r, stretch, 1e-9, &format!("{p:?}"));
                if near(p[2], 20.0) {
                    on_top += 1;
                } else {
                    on_side += 1;
                }
            } else if near(p[0], 0.0) || near(p[0], width) {
                // inside an end face: no edge is longer
                close(r, 1.0, 1e-9, &format!("end {p:?}"));
                on_end += 1;
            }
        }
        // the whole top is listed, so there is no point of it that is colder
        let cells = resolution as usize;
        assert!(
            on_top >= (cells + 1) * (cells + 1),
            "{on_top} points on the top"
        );
        assert!(on_side > 0);
        // the points inside the end faces were not listed above 0.5 (they are 1.0 and were)
        assert!(on_end > 0);
        let max = h["summary"]["max_ratio"].as_f64().unwrap();
        close(max, stretch, 1e-9, "max");
    }
}

/// The stretch of a triangle by sampling: the lengths of the images of unit vectors in the plane
/// of the triangle, in every direction (the map is a scaling of the axes, so a vector goes to
/// `scale * t`): the largest, or one over the smallest, whichever is greater.
fn sampled_stretch(tri: [V3; 3], scale: V3) -> f64 {
    let e = sub(tri[1], tri[0]);
    let f = sub(tri[2], tri[0]);
    let un = |a: V3| {
        let l = len(a);
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let e1 = un(e);
    let dot = f[0] * e1[0] + f[1] * e1[1] + f[2] * e1[2];
    let e2 = un([f[0] - dot * e1[0], f[1] - dot * e1[1], f[2] - dot * e1[2]]);
    let (mut lo, mut hi) = (f64::MAX, 0.0f64);
    let n = 40_000;
    for k in 0..n {
        let a = std::f64::consts::PI * k as f64 / n as f64;
        let t = [0, 1, 2].map(|c| a.cos() * e1[c] + a.sin() * e2[c]);
        let l = len([t[0] * scale[0], t[1] * scale[1], t[2] * scale[2]]);
        lo = lo.min(l);
        hi = hi.max(l);
    }
    hi.max(1.0 / lo).max(1.0)
}

#[test]
fn the_heat_of_a_triangle_is_its_largest_principal_stretch_whatever_its_shape() {
    use sf_sculpt::layer::triangle_stretch;
    // a right triangle, a thin sliver and a tilted one, each scaled along the axes in several ways
    let tris: [[V3; 3]; 3] = [
        [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 4.0, 0.0]],
        [[0.0, 0.0, 0.0], [10.0, 0.1, 0.0], [10.0, 0.0, 0.0]],
        [[1.0, 2.0, 3.0], [2.0, 4.0, 3.5], [0.5, 3.0, 5.0]],
    ];
    for t in tris {
        for scale in [
            [2.5, 1.0, 1.0],
            [0.4, 1.0, 1.0],
            [2.0, 0.8, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 3.0, 0.5],
        ] {
            let now = t.map(|p| [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]]);
            close(
                triangle_stretch(t, now).unwrap(),
                sampled_stretch(t, scale),
                1e-6,
                &format!("{t:?} by {scale:?}"),
            );
        }
        // moved and turned: no stretch
        let moved = t.map(|p| [-p[1] + 5.0, p[0], p[2] + 1.0]);
        close(triangle_stretch(t, moved).unwrap(), 1.0, 1e-9, "rigid");
    }
    // a triangle in the XY plane scaled 2.5 along X is exactly 2.5 (it holds the X direction)
    let flat = [[0.0; 3], [3.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
    close(
        triangle_stretch(flat, flat.map(|p| [p[0] * 2.5, p[1], p[2]])).unwrap(),
        2.5,
        1e-9,
        "flat",
    );
    // a triangle without area has no stretch to measure
    assert!(
        triangle_stretch([[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], [[0.0; 3]; 3]).is_none()
    );
}

#[test]
fn a_triangle_on_a_removed_face_does_not_heat_the_points_it_shares_with_a_face_that_is_left() {
    // a box 40 x 30 x 20 made 60 deep (y: 2 times) without its min_x face: the points on the
    // edge x = 0, y = 0 are also on the face y = 0, which is not stretched at all (its edges go
    // along x and z), so they are 1 hot; the triangles of the removed face would make them 2
    let mut rig = Rig::new();
    rig.ok("sculpt.create", json!({"name": "c", "shape": "box", "width": 40, "depth": 30, "height": 20, "resolution": 8}));
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    let r = rig.ok(
        "sculpt.resize_frame",
        json!({"depth": 60, "removed_faces": ["min_x"]}),
    );
    let h = rig.ok("sculpt.heat", json!({"threshold": 0.5, "limit": 1_000_000}));
    let mut edge = 0;
    for e in h["above"].as_array().unwrap() {
        let p: Vec<f64> = e["position"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let near = |x: f64, to: f64| (x - to).abs() < 1e-9;
        // the cells are 2.5 mm high: the triangles of the removed face next to the top and the
        // bottom still have all three corners on faces that are left (the top and the bottom
        // face), so the points at 2.5 and 17.5 on the edge are 2 hot; the five between are 1
        if near(p[0], 0.0) && near(p[1], 0.0) && p[2] > 2.5 + 1e-9 && p[2] < 17.5 - 1e-9 {
            close(e["ratio"].as_f64().unwrap(), 1.0, 1e-9, &format!("{p:?}"));
            edge += 1;
        }
        // on the top, which is stretched 2 times in y, every point is 2 hot
        if near(p[2], 20.0) {
            close(e["ratio"].as_f64().unwrap(), 2.0, 1e-9, &format!("{p:?}"));
        }
    }
    assert_eq!(
        edge, 5,
        "the five points of the edge away from the top and the bottom"
    );
    // the answer of the resize counts the same points hot
    let above = r["stretch"]["anchors_above"].as_u64().unwrap();
    let again = rig.ok("sculpt.heat", json!({"threshold": 1.5}));
    assert_eq!(above, again["summary"]["anchors_above"].as_u64().unwrap());
}

#[test]
fn the_inflate_direction_is_the_own_normal_at_the_rim_and_the_area_normal_at_the_centre() {
    use sf_sculpt::brush::{area_normal, inflate_direction};
    let unit = |v: V3| {
        let l = len(v);
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let (n1, n2, n3) = (
        [0.0, 0.0, 1.0],
        unit([1.0, 0.0, 1.0]),
        unit([0.0, 1.0, 1.0]),
    );
    // the area normal is the sum of the normals weighted by the fall-off, as a unit vector
    let got = area_normal(&[n1, n2, n3], &[3.0, 1.0, 0.0]).unwrap();
    let want = unit([
        3.0 * n1[0] + n2[0],
        3.0 * n1[1] + n2[1],
        3.0 * n1[2] + n2[2],
    ]);
    for c in 0..3 {
        close(got[c], want[c], 1e-12, "area normal");
    }
    // normals that cancel give none, and so do no weights
    assert!(area_normal(&[[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]], &[1.0, 1.0]).is_none());
    assert!(area_normal(&[n1], &[0.0]).is_none());
    // the blend: own at weight 0, the area normal at 1, the unit mean of the two at 1/2
    let (own, area) = (n2, n1);
    for c in 0..3 {
        close(
            inflate_direction(own, Some(area), 0.0)[c],
            own[c],
            1e-12,
            "rim",
        );
        close(
            inflate_direction(own, Some(area), 1.0)[c],
            area[c],
            1e-12,
            "centre",
        );
        close(
            inflate_direction(own, None, 0.7)[c],
            own[c],
            1e-12,
            "no area normal",
        );
    }
    let half = inflate_direction(own, Some(area), 0.5);
    let mean = unit([own[0] + area[0], own[1] + area[1], own[2] + area[2]]);
    for c in 0..3 {
        close(half[c], mean[c], 1e-12, "half way");
    }
    close(len(half), 1.0, 1e-12, "a unit vector");
}
