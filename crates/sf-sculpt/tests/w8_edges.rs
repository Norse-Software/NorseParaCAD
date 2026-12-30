#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Smooth across hard edges and brushes that take hold of sharp edges (tester feedback,
//! wave 8). Every expectation is worked out here from the skin of a box 40 x 40 x 20 with 20
//! cells along every edge (2 mm in x and y, 1 mm in z), not taken from the code.

mod cmd_common;

use cmd_common::{Rig, close};
use serde_json::json;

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

fn points(rig: &mut Rig) -> Vec<V3> {
    let m = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    serde_json::from_value(m["points"].clone()).unwrap()
}

fn d(a: V3, b: V3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The number of the skin point at `p` on the untouched box.
fn index_of(pts: &[V3], p: V3) -> usize {
    pts.iter()
        .position(|q| d(*q, p) < 1e-9)
        .unwrap_or_else(|| panic!("no skin point at {p:?}"))
}

fn moved(before: &[V3], after: &[V3]) -> Vec<V3> {
    let mut out: Vec<V3> = before
        .iter()
        .zip(after)
        .filter(|(a, b)| d(**a, **b) > 1e-9)
        .map(|(a, _)| *a)
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

#[test]
fn smooth_rounds_a_hard_box_edge_by_the_laplacian_worked_out_by_hand() {
    let mut rig = cube();
    let before = points(&mut rig);
    let k = index_of(&before, [20.0, 0.0, 20.0]);
    // the point in the middle of the edge where the top (z = 20) meets the front (y = 0). Its
    // neighbours on the skin: along the edge (18, 0, 20) and (22, 0, 20); on the top (20, 2, 20)
    // and, across the diagonal of the cell, (22, 2, 20); on the front (20, 0, 19) and, across the
    // diagonal, (18, 0, 19). Their average is (20, 4/6, (4 * 20 + 2 * 19) / 6): the point moves
    // by L = (0, 2/3, -1/3), into the box. A brush of radius 0.5 reaches this point alone, so its
    // neighbours stay where they are, and N strokes of strength s take it the share
    // 1 - (1 - s)^N of the way: 1 - 0.5^3 = 0.875 for three strokes of strength 0.5.
    for _ in 0..3 {
        let s = rig.ok(
            "sculpt.stroke",
            json!({"layer": "a", "centre": [0.5, 0.0, 1.0], "radius": 0.5,
                   "brush": {"kind": "smooth", "strength": 0.5, "falloff": "constant", "collide": false}}),
        );
        assert_eq!(s["stroke"]["affected_anchors"], json!(1), "{s}");
    }
    let after = points(&mut rig);
    let share = 1.0 - 0.5f64.powi(3);
    let want = [20.0, share * 2.0 / 3.0, 20.0 - share / 3.0];
    for c in 0..3 {
        close(
            after[k][c],
            want[c],
            1e-9,
            "the edge point after three smooth strokes",
        );
    }
    // nothing else moved
    assert_eq!(moved(&before, &after), vec![[20.0, 0.0, 20.0]]);
}

#[test]
fn on_a_layer_at_half_weight_the_point_seen_still_moves_by_the_laplacian() {
    // the layer adds half of its offsets: the stroke stores twice the move so the point seen
    // moves by s L = 0.5 (0, 2/3, -1/3)
    let mut rig = cube();
    rig.ok(
        "sculpt.layer_set_weight",
        json!({"layer": "a", "weight": 0.5}),
    );
    let before = points(&mut rig);
    let k = index_of(&before, [20.0, 0.0, 20.0]);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.0, 1.0], "radius": 0.5,
               "brush": {"kind": "smooth", "strength": 0.5, "falloff": "constant", "collide": false}}),
    );
    let after = points(&mut rig);
    for (c, want) in [20.0, 1.0 / 3.0, 20.0 - 1.0 / 6.0].iter().enumerate() {
        close(
            after[k][c],
            *want,
            1e-9,
            "the edge point on a half-weight layer",
        );
    }
}

#[test]
fn smooth_on_a_hidden_layer_leaves_the_shape_seen_alone() {
    // a hidden layer cannot move what is seen: it smooths its own offsets, none here
    let mut rig = cube();
    rig.ok(
        "sculpt.layer_set_visible",
        json!({"layer": "a", "visible": false}),
    );
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.0, 1.0], "radius": 8,
               "brush": {"kind": "smooth", "collide": false}}),
    );
    assert_eq!(s["stroke"]["affected_anchors"], json!(0));
}

#[test]
fn smooth_on_a_flat_face_away_from_the_edges_changes_nothing() {
    // the top is a regular grid: every point is the average of its six neighbours already
    let mut rig = cube();
    let v = rig.volume();
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1.0], "radius": 15, "brush": {"kind": "smooth"}}),
    );
    assert_eq!(s["stroke"]["affected_anchors"], json!(0));
    assert_eq!(rig.volume().to_bits(), v.to_bits());
}

#[test]
fn a_wide_smooth_over_an_edge_takes_volume_off_the_box_and_moves_every_edge_point_inwards() {
    let mut rig = cube();
    let v0 = rig.volume();
    let before = points(&mut rig);
    for _ in 0..5 {
        rig.ok(
            "sculpt.stroke",
            json!({"layer": "a", "centre": [0.5, 0.0, 1.0], "radius": 8,
                   "brush": {"kind": "smooth", "collide": false}}),
        );
    }
    let after = points(&mut rig);
    // the edge points under the brush (x from 14 to 26) went into the box: y up, z down
    for x in [14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0] {
        let k = index_of(&before, [x, 0.0, 20.0]);
        assert!(after[k][1] > 0.05, "{x}: {:?}", after[k]);
        assert!(after[k][2] < 19.95, "{x}: {:?}", after[k]);
    }
    assert!(rig.volume() < v0 - 1.0, "{} against {v0}", rig.volume());
}

#[test]
fn a_brush_within_one_cell_of_a_sharp_edge_reaches_the_points_on_both_sides() {
    let mut rig = cube();
    let before = points(&mut rig);
    // half a cell in from the edge, on the top
    let c = [20.0, 0.5, 20.0];
    let r = 3.0;
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "point": c, "radius": r, "depth": 1,
               "brush": {"kind": "draw", "falloff": "constant", "collide": false}}),
    );
    let after = points(&mut rig);
    // the grid points of the top (x, y even, z = 20) and of the front (x even, y = 0, z whole)
    // nearer than 3 mm: on the top y = 0 or 2 with x = 18, 20, 22 (y = 4 is 3.5 away); on the
    // front z = 19 (1.25 + dx^2 < 9) and z = 18 (4.25 + dx^2 < 9) with x = 18, 20, 22
    let mut want: Vec<V3> = Vec::new();
    for x in [18.0, 20.0, 22.0] {
        for (y, z) in [(0.0, 20.0), (2.0, 20.0), (0.0, 19.0), (0.0, 18.0)] {
            want.push([x, y, z]);
        }
    }
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(want.len(), 12);
    assert_eq!(moved(&before, &after), want);
}

/// A spike pulled out of the front edge with grab: the point of the edge at (20, 0, 20) goes
/// by the whole drag, out and to the side, to (35, -30, 20).
fn spiked() -> (Rig, Vec<V3>, usize) {
    let mut rig = cube();
    let bare = points(&mut rig);
    let k = index_of(&bare, [20.0, 0.0, 20.0]);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.0, 1.0], "radius": 6, "drag": [15, -30, 0],
               "brush": {"kind": "grab", "collide": false}}),
    );
    let now = points(&mut rig);
    for (c, want) in [35.0, -30.0, 20.0].iter().enumerate() {
        close(now[k][c], *want, 1e-9, "the tip of the spike");
    }
    (rig, now, k)
}

#[test]
fn a_brush_on_the_tip_of_a_pulled_out_spike_takes_hold_of_the_tip() {
    let (mut rig, before, k) = spiked();
    // the nearest place of the bare box to the tip is (35, 0, 20), 15 mm from where the tip came
    // from: a brush centred there would miss the spike. The brush is centred where the tip came
    // from, the middle of the front top edge, [0.5, 0, 1] on the unit box.
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "point": [35, -30, 20], "radius": 4, "depth": 1,
               "brush": {"kind": "draw", "falloff": "constant", "collide": false}}),
    );
    let centre: V3 = serde_json::from_value(s["stroke"]["centre"].clone()).unwrap();
    for (c, want) in [0.5, 0.0, 1.0].iter().enumerate() {
        close(
            centre[c],
            *want,
            1e-9,
            "the centre is where the tip came from",
        );
    }
    let after = points(&mut rig);
    assert!(
        d(after[k], before[k]) > 0.5,
        "the tip did not move: {:?}",
        after[k]
    );
}

#[test]
fn smooth_on_the_tip_of_a_spike_pulls_it_back_towards_its_neighbours() {
    let (mut rig, before, k) = spiked();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "point": [35, -30, 20], "radius": 2,
               "brush": {"kind": "smooth", "collide": false}}),
    );
    let after = points(&mut rig);
    // the tip is far out from the rest of the spike: a smooth step moves it a long way
    assert!(
        d(after[k], before[k]) > 1.0,
        "{:?} {:?}",
        before[k],
        after[k]
    );
    // and nearer the box
    assert!(after[k][1] > before[k][1]);
}

#[test]
fn a_point_halfway_along_a_spike_side_is_found_on_the_spike() {
    let (mut rig, before, k) = spiked();
    // halfway between the tip and the edge point beside it, which did not move all the way
    let side = index_of(&points(&mut cube()), [22.0, 0.0, 20.0]);
    let mid = [0, 1, 2].map(|c| 0.5 * (before[k][c] + before[side][c]));
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "point": mid, "radius": 3, "depth": 1,
               "brush": {"kind": "draw", "falloff": "constant", "collide": false}}),
    );
    // the place it came from lies on the front top edge between x = 20 and 22, far from the
    // nearest place of the bare box to the point (x about 28, y = 0)
    let centre: V3 = serde_json::from_value(s["stroke"]["centre"].clone()).unwrap();
    assert!(
        centre[0] > 0.5 - 1e-9 && centre[0] < 0.55 + 1e-9,
        "{centre:?}"
    );
    close(centre[1], 0.0, 1e-9, "on the front");
    close(centre[2], 1.0, 1e-9, "on the top edge");
    let after = points(&mut rig);
    assert!(d(after[k], before[k]) > 0.5, "the tip did not move");
}

#[test]
fn the_nearest_point_of_a_triangle_by_hand() {
    use sf_sculpt::pick::closest_on_triangle;
    let t = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
    // above the inside: straight down, weights from the area coordinates
    let (q, w) = closest_on_triangle([1.0, 1.0, 5.0], t);
    assert_eq!(q, [1.0, 1.0, 0.0]);
    for (a, b) in w.iter().zip([0.5, 0.25, 0.25]) {
        close(*a, b, 1e-12, "weights inside");
    }
    // beyond a corner
    let (q, w) = closest_on_triangle([-1.0, -2.0, 1.0], t);
    assert_eq!((q, w), ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
    // beside the long edge: onto it at its middle
    let (q, w) = closest_on_triangle([3.0, 3.0, 0.0], t);
    for (a, b) in q.iter().zip([2.0, 2.0, 0.0]) {
        close(*a, b, 1e-12, "on the long edge");
    }
    for (a, b) in w.iter().zip([0.0, 0.5, 0.5]) {
        close(*a, b, 1e-12, "weights on the long edge");
    }
}

/// A spike pulled straight out of the front edge in ten grabs of 3 mm with "Stop at surfaces"
/// on (as in the window), each at the tip as it is then: the tip goes to (20, -30, 20).
fn clean_spike() -> (Rig, Vec<V3>, usize) {
    let mut rig = cube();
    let k = index_of(&points(&mut rig), [20.0, 0.0, 20.0]);
    for _ in 0..10 {
        let tip = points(&mut rig)[k];
        let s = rig.ok(
            "sculpt.stroke",
            json!({"layer": "a", "point": tip, "radius": 6, "drag": [0, -3, 0],
                   "brush": {"kind": "grab"}}),
        );
        assert_eq!(s["stroke"]["stopped"], json!(false), "{s}");
    }
    let now = points(&mut rig);
    for (c, want) in [20.0, -30.0, 20.0].iter().enumerate() {
        close(now[k][c], *want, 1e-9, "the tip of the clean spike");
    }
    (rig, now, k)
}

#[test]
fn with_stop_at_surfaces_on_smooth_and_grab_still_take_hold_of_the_spike_tip() {
    // "Stop at surfaces" is on by default in the window: it does not hold the tip of a thin
    // spike back from a smooth or from a grab that lifts it (a spike that already crosses itself
    // is another matter: there a stroke that makes a new crossing is held back, by design)
    let (mut rig, before, k) = clean_spike();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "point": before[k], "radius": 2, "brush": {"kind": "smooth"}}),
    );
    let after = points(&mut rig);
    assert!(d(after[k], before[k]) > 1.0, "smooth: {:?}", after[k]);
    let (mut rig, before, k) = clean_spike();
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "point": before[k], "radius": 3, "drag": [0, 0, 5],
               "brush": {"kind": "grab"}}),
    );
    assert_eq!(s["stroke"]["stopped"], json!(false), "{s}");
    let after = points(&mut rig);
    // the tip is at the centre of the grab: it goes up by the whole drag
    for (c, want) in [20.0, -30.0, 25.0].iter().enumerate() {
        close(after[k][c], *want, 1e-9, "the lifted tip");
    }
}
