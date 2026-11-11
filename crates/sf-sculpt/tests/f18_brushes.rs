#![allow(clippy::unwrap_used, clippy::expect_used)]
//! F18 (BUG-03): the brushes on a cube. Pinch, Inflate and Flatten as a tester saw them. Every
//! expectation is worked out here from the box 40 x 40 x 20 with 2 mm cells (the top face z = 20
//! is a regular grid), not taken from the code.

mod cmd_common;

use cmd_common::Rig;
use serde_json::{Value, json};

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

fn mesh(rig: &mut Rig) -> Vec<V3> {
    let m: Value = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    serde_json::from_value(m["points"].clone()).unwrap()
}

fn dist(a: V3, b: V3) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// The longest way any point of `after` moved from where it was in `before`.
fn most_moved(before: &[V3], after: &[V3]) -> f64 {
    before
        .iter()
        .zip(after)
        .map(|(a, b)| dist(*a, *b))
        .fold(0.0, f64::max)
}

// ---------------------------------------------------------------- flatten

#[test]
fn flatten_over_the_edge_of_a_flat_cube_leaves_it_as_it_is() {
    let mut rig = cube();
    let before = mesh(&mut rig);
    // 4 mm from the front edge of the top face, with a brush that reaches 8 mm down the side
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 36, 20], "radius": 8, "brush": {"kind": "flatten"}}),
    );
    let after = mesh(&mut rig);
    let moved = most_moved(&before, &after);
    assert!(moved < 1e-9, "a flat cube was dented by {moved}");
}

#[test]
fn flatten_over_a_corner_of_a_flat_cube_leaves_it_as_it_is() {
    let mut rig = cube();
    let before = mesh(&mut rig);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [37, 37, 20], "radius": 9, "brush": {"kind": "flatten"}}),
    );
    let moved = most_moved(&before, &mesh(&mut rig));
    assert!(moved < 1e-9, "a flat cube was dented by {moved}");
}

#[test]
fn a_bump_near_the_edge_is_flattened_without_touching_the_side_or_overshooting() {
    let mut rig = cube();
    // a bump of 3 mm, 6 mm from the front edge
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 34, 20], "radius": 6, "depth": 3}),
    );
    let before = mesh(&mut rig);
    let (r, strength) = (10.0, 1.0);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 34, 20], "radius": r,
               "brush": {"kind": "flatten", "strength": strength}}),
    );
    let after = mesh(&mut rig);
    let top_before: Vec<f64> = before
        .iter()
        .filter(|p| p[2] > 19.9 && p[1] < 39.9)
        .map(|p| p[2])
        .collect();
    let (lo, hi) = top_before
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), z| (l.min(*z), h.max(*z)));
    for (a, b) in before.iter().zip(&after) {
        // (the points on the edge itself are on the top as well)
        let on_front = a[1] > 39.9 && a[2] < 19.9;
        let on_top = a[2] > 19.9 && a[1] < 39.9;
        if on_front {
            // the front face is not the surface under the brush: it is left alone
            assert!(dist(*a, *b) < 1e-9, "the side moved: {a:?} to {b:?}");
        }
        if on_top {
            // no overshoot: the top stays within the heights it had
            assert!(b[2] >= lo - 1e-9 && b[2] <= hi + 1e-9, "{a:?} to {b:?}");
        }
    }
    // and the bump came down
    let peak = |m: &[V3]| m.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    assert!(
        peak(&after) < peak(&before) - 0.3,
        "{} to {}",
        peak(&before),
        peak(&after)
    );
}

#[test]
fn flatten_never_moves_a_point_further_from_a_plane_than_it_was() {
    let mut rig = cube();
    // two bumps and a dent, the same on both sides of the middle of the brush, so the plane is
    // level (the average normal is straight up)
    for at in [[14.0, 20.0, 20.0], [26.0, 20.0, 20.0]] {
        rig.ok(
            "sculpt.stroke",
            json!({"layer": "a", "at_point": at, "radius": 5, "depth": 2.5}),
        );
    }
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 20, 20], "radius": 3, "depth": -1.5}),
    );
    let before = mesh(&mut rig);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 20, 20], "radius": 12,
               "brush": {"kind": "flatten", "strength": 0.7}}),
    );
    let after = mesh(&mut rig);
    // there is a plane z = z0 that every point moved towards: for a point that went up it is
    // above the middle of the move, for one that went down below it
    let (mut above, mut below) = (f64::MIN, f64::MAX);
    let mut moved = 0;
    for (a, b) in before.iter().zip(&after) {
        if (a[2] - b[2]).abs() < 1e-9 {
            continue;
        }
        moved += 1;
        let middle = 0.5 * (a[2] + b[2]);
        if b[2] > a[2] {
            above = above.max(middle);
        } else {
            below = below.min(middle);
        }
    }
    assert!(moved > 50, "{moved}");
    assert!(
        above <= below + 1e-9,
        "no plane is nearer to every point than before: {above} against {below}"
    );
}

// ---------------------------------------------------------------- inflate and push

#[test]
fn inflate_moves_no_point_further_than_draw_does_for_the_same_settings() {
    // the same touch, depth 2, default strength: on a flat top, on the edge and at a corner
    for at in [[20.0, 20.0, 20.0], [20.0, 38.0, 20.0], [38.0, 38.0, 20.0]] {
        let mut draw = cube();
        let mut inflate = cube();
        let bare = mesh(&mut cube());
        draw.ok(
            "sculpt.stroke",
            json!({"layer": "a", "at_point": at, "radius": 8, "depth": 2}),
        );
        inflate.ok(
            "sculpt.stroke",
            json!({"layer": "a", "at_point": at, "radius": 8, "depth": 2,
                   "brush": {"kind": "inflate"}}),
        );
        let (d, i) = (mesh(&mut draw), mesh(&mut inflate));
        let (md, mi) = (most_moved(&bare, &d), most_moved(&bare, &i));
        assert!(md > 1.9 && md <= 2.0 + 1e-9, "draw {md}");
        assert!(mi <= md + 1e-9, "at {at:?}: inflate moved {mi}, draw {md}");
    }
}

// ---------------------------------------------------------------- pinch

#[test]
fn pinch_on_a_flat_face_only_moves_points_within_it_and_on_a_bump_it_narrows_the_bump() {
    let mut rig = cube();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 20, 20], "radius": 8, "depth": 3}),
    );
    let bump = mesh(&mut rig);
    let volume0 = rig.volume();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 20, 20], "radius": 10,
               "brush": {"kind": "pinch", "falloff": "linear", "strength": 0.5}}),
    );
    let pinched = mesh(&mut rig);
    let mut towards = 0;
    for (a, b) in bump.iter().zip(&pinched) {
        let (da, db) = (
            (a[0] - 20.0).hypot(a[1] - 20.0),
            (b[0] - 20.0).hypot(b[1] - 20.0),
        );
        if a[2] > 19.9 && da < 10.0 && da > 1e-9 {
            // towards the centre by the fall-off of the brush: 0.5 * (1 - d / 10) of the way
            let w = 0.5 * (1.0 - da / 10.0);
            assert!((db - da * (1.0 - w)).abs() < 1e-9, "{a:?} to {b:?}");
            // the height of the point (its part of the bump) went with it
            assert!((b[2] - a[2]).abs() < 1e-9, "{a:?} to {b:?}");
            towards += 1;
        }
    }
    assert!(towards > 40, "{towards}");
    // the bump is narrower, so it holds less
    assert!(
        rig.volume() < volume0 - 1.0,
        "{} against {volume0}",
        rig.volume()
    );
}
