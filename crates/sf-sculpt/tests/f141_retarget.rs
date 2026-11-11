//! F14.1: re-bake and retarget. Positions are worked out here from the brush formula
//! (1 - (d / radius)^2)^2 on the frames' grids.

#![allow(clippy::unwrap_used)] // helpers in a test file

use sf_sculpt::{BoxFrame, Brush, CylinderFrame, Layer, Region, Skin, StretchMode, evaluate};
use std::f64::consts::PI;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn w(d: f64, radius: f64) -> f64 {
    (1.0 - (d / radius).powi(2)).powi(2)
}

fn bumped(mode: StretchMode) -> (Skin, BoxFrame, Layer) {
    let skin = Skin::on_box(16);
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let mut layer = Layer::new("bump", mode);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [20.0, 20.0, 10.0],
            radius: 10.0,
            depth: 3.0,
        },
    );
    (skin, frame, layer)
}

fn z_of(skin: &Skin, pts: &[[f64; 3]], a: [u32; 3]) -> f64 {
    pts[skin.number_of(a).unwrap() as usize][2]
}

#[test]
fn strokes_are_stored_in_parameter_terms_in_order() {
    let (skin, frame, mut layer) = bumped(StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [10.0, 30.0, 10.0],
            radius: 4.0,
            depth: -1.0,
        },
    );
    let s = layer.strokes();
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].centre, [0.5, 0.5, 1.0]);
    assert_eq!((s[0].radius, s[0].depth), (10.0, 3.0));
    assert_eq!(s[1].centre, [0.25, 0.75, 1.0]);
    assert_eq!((s[1].radius, s[1].depth), (4.0, -1.0));
}

#[test]
fn without_retarget_the_bump_stretches_with_the_wider_box() {
    let (skin, _, layer) = bumped(StretchMode::AbsoluteDepth);
    let wide = BoxFrame::new(80.0, 40.0, 10.0);
    let pts = evaluate(&skin, &wide, &[layer]);
    // anchor 9 is at x = 45 now, made at x = 22.5 (2.5 mm from the centre): w(2.5) of 3
    assert!(close(
        z_of(&skin, &pts, [9, 8, 16]),
        10.0 + 3.0 * w(2.5, 10.0)
    ));
    assert!(close(
        z_of(&skin, &pts, [10, 8, 16]),
        10.0 + 3.0 * w(5.0, 10.0)
    ));
}

#[test]
fn retarget_replays_the_strokes_on_the_wider_box() {
    let (skin, _, mut layer) = bumped(StretchMode::AbsoluteDepth);
    let wide = BoxFrame::new(80.0, 40.0, 10.0);
    let n = layer.retarget(&skin, &wide, &Region::All);
    let pts = evaluate(&skin, &wide, &[layer]);
    // the centre of the top is now (40, 20); the grid is 5 mm along x and 2.5 along y
    // anchor 9: 5 mm from the centre; anchor 10: 10 mm (outside, nothing); anchor 8: the centre
    assert!(close(z_of(&skin, &pts, [8, 8, 16]), 13.0));
    assert!(close(
        z_of(&skin, &pts, [9, 8, 16]),
        10.0 + 3.0 * w(5.0, 10.0)
    ));
    assert!(close(z_of(&skin, &pts, [10, 8, 16]), 10.0));
    assert!(close(
        z_of(&skin, &pts, [7, 8, 16]),
        10.0 + 3.0 * w(5.0, 10.0)
    ));
    // along y the grid is the old one: anchor 10 in y is 5 mm away
    assert!(close(
        z_of(&skin, &pts, [8, 10, 16]),
        10.0 + 3.0 * w(5.0, 10.0)
    ));
    // anchors with an offset: the disk of radius 10 on the 5 x 2.5 grid, counted by hand:
    // x offsets -5, 0, 5 against y offsets in steps of 2.5 with x^2 + y^2 < 100
    let mut count = 0;
    for ix in -1i32..=1 {
        for iy in -3i32..=3 {
            let (x, y) = (5.0 * f64::from(ix), 2.5 * f64::from(iy));
            if x * x + y * y < 100.0 {
                count += 1;
            }
        }
    }
    // x = 0: |y| < 10 gives iy -3..=3 (7); x = +-5: |y| < 8.66 gives iy -3..=3 (7 each)
    assert_eq!(count, 21);
    assert_eq!(n, 21);
}

#[test]
fn retarget_of_a_region_leaves_the_rest_as_it_was() {
    let (skin, _, mut layer) = bumped(StretchMode::AbsoluteDepth);
    let wide = BoxFrame::new(80.0, 40.0, 10.0);
    // a ball of 3 mm around the new centre holds only the centre anchor
    let region = Region::around(&wide, [40.0, 20.0, 10.0], 3.0);
    layer.retarget(&skin, &wide, &region);
    let pts = evaluate(&skin, &wide, &[layer]);
    assert!(close(z_of(&skin, &pts, [8, 8, 16]), 13.0));
    // anchor 9 is outside the region: it still has the stretched value made at x = 22.5
    assert!(close(
        z_of(&skin, &pts, [9, 8, 16]),
        10.0 + 3.0 * w(2.5, 10.0)
    ));
}

#[test]
fn rebake_keeps_the_shape_and_protects_it_from_retarget() {
    let (skin, _, mut layer) = bumped(StretchMode::AbsoluteDepth);
    let wide = BoxFrame::new(80.0, 40.0, 10.0);
    let before = evaluate(&skin, &wide, std::slice::from_ref(&layer));
    let baked = layer.rebake(&skin, &wide, &Region::All);
    assert!(baked > 0);
    let after = evaluate(&skin, &wide, std::slice::from_ref(&layer));
    for (a, b) in before.iter().zip(&after) {
        for k in 0..3 {
            assert!(close(a[k], b[k]));
        }
    }
    // a retarget over everything now changes nothing: the stretched shape is the truth
    layer.retarget(&skin, &wide, &Region::All);
    let again = evaluate(&skin, &wide, &[layer]);
    for (a, b) in before.iter().zip(&again) {
        for k in 0..3 {
            assert!(close(a[k], b[k]));
        }
    }
}

#[test]
fn rebake_of_one_area_leaves_the_other_area_to_the_retarget() {
    let (skin, _, mut layer) = bumped(StretchMode::AbsoluteDepth);
    let wide = BoxFrame::new(80.0, 40.0, 10.0);
    // bake the area within 6 mm of the centre (x from 34 to 46: anchors 7 to 9)
    layer.rebake(
        &skin,
        &wide,
        &Region::around(&wide, [40.0, 20.0, 10.0], 6.0),
    );
    layer.retarget(&skin, &wide, &Region::All);
    let pts = evaluate(&skin, &wide, &[layer]);
    // anchor 9 (x = 45) is inside the baked area: still the stretched 3 w(2.5)
    assert!(close(
        z_of(&skin, &pts, [9, 8, 16]),
        10.0 + 3.0 * w(2.5, 10.0)
    ));
    // anchor 10 (x = 50, 10 mm from the centre) is outside it: replayed, so flat
    assert!(close(z_of(&skin, &pts, [10, 8, 16]), 10.0));
}

#[test]
fn strokes_after_a_rebake_are_replayed_on_top_of_it() {
    let (skin, _, mut layer) = bumped(StretchMode::AbsoluteDepth);
    let wide = BoxFrame::new(80.0, 40.0, 10.0);
    layer.rebake(&skin, &wide, &Region::All);
    layer.stroke(
        &skin,
        &wide,
        Brush {
            centre: [40.0, 20.0, 10.0],
            radius: 10.0,
            depth: 1.0,
        },
    );
    let direct = evaluate(&skin, &wide, std::slice::from_ref(&layer));
    assert!(close(z_of(&skin, &direct, [8, 8, 16]), 14.0));
    layer.retarget(&skin, &wide, &Region::All);
    let pts = evaluate(&skin, &wide, &[layer]);
    // the baked 3 w(2.5) from the stretch plus the new 1 w(5) on the wide grid
    assert!(close(z_of(&skin, &pts, [8, 8, 16]), 14.0));
    assert!(close(
        z_of(&skin, &pts, [9, 8, 16]),
        10.0 + 3.0 * w(2.5, 10.0) + w(5.0, 10.0)
    ));
}

#[test]
fn hand_edits_survive_a_retarget() {
    let (skin, frame, mut layer) = bumped(StretchMode::AbsoluteDepth);
    // push an outside anchor 0.5 mm by hand: it has no stroke behind it
    layer.add_local([2, 2, 16], &skin, &frame, 0.5, [0.0, 0.0]);
    let wide = BoxFrame::new(80.0, 40.0, 10.0);
    layer.retarget(&skin, &wide, &Region::All);
    let pts = evaluate(&skin, &wide, &[layer]);
    assert!(close(z_of(&skin, &pts, [2, 2, 16]), 10.5));
}

#[test]
fn every_mode_gives_the_same_shape_after_a_retarget_but_not_before() {
    let wide = BoxFrame::new(80.0, 40.0, 20.0);
    let mut shapes = Vec::new();
    let mut follow = Vec::new();
    for mode in [
        StretchMode::AbsoluteDepth,
        StretchMode::Proportional,
        StretchMode::Free,
    ] {
        let (skin, _, mut layer) = bumped(mode);
        follow.push(evaluate(&skin, &wide, std::slice::from_ref(&layer)));
        layer.retarget(&skin, &wide, &Region::All);
        shapes.push(evaluate(&skin, &wide, &[layer]));
    }
    for k in 1..3 {
        for (a, b) in shapes[0].iter().zip(&shapes[k]) {
            for c in 0..3 {
                assert!(close(a[c], b[c]));
            }
        }
    }
    // the top is at z = 20 now; the stroke, replayed, is still a 3 mm bump on it
    let (skin, _, _) = bumped(StretchMode::Free);
    assert!(close(z_of(&skin, &shapes[0], [8, 8, 16]), 23.0));
    // following the frame, the three modes disagree (proportional makes the bump 6 mm)
    assert!(close(z_of(&skin, &follow[0], [8, 8, 16]), 23.0));
    assert!(close(z_of(&skin, &follow[1], [8, 8, 16]), 26.0));
}

#[test]
fn retarget_on_a_cylinder_gives_a_brush_of_the_same_size_on_the_bigger_wall() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let skin = Skin::on_frame(&frame, 8);
    let mut layer = Layer::new("wall", StretchMode::AbsoluteDepth);
    layer.stroke(
        &skin,
        &frame,
        Brush {
            centre: [10.0, 0.0, 10.0],
            radius: 4.0,
            depth: 2.0,
        },
    );
    let big = CylinderFrame::new(20.0, 20.0);
    let neighbour = skin.number_of([1, 4, 8]).unwrap() as usize;
    let radius_of = |pts: &[[f64; 3]]| pts[neighbour][0].hypot(pts[neighbour][1]);
    // following the wall: made on radius 10 where the chord to the next anchor is 2 r sin(pi/32)
    let chord = |r: f64| 2.0 * r * (PI / 32.0).sin();
    let follow = evaluate(&skin, &big, std::slice::from_ref(&layer));
    assert!((radius_of(&follow) - (20.0 + 2.0 * w(chord(10.0), 4.0))).abs() < 1e-9);
    // replayed: on radius 20 the chord is twice as long, so the push is weaker
    layer.retarget(&skin, &big, &Region::All);
    let replay = evaluate(&skin, &big, &[layer]);
    assert!((radius_of(&replay) - (20.0 + 2.0 * w(chord(20.0), 4.0))).abs() < 1e-9);
    assert!(radius_of(&replay) < radius_of(&follow));
}
