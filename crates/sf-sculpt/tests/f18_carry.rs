//! F18 (BUG-01): carrying a sculpt onto the skin of a body that has other faces now. A new anchor
//! takes the old sculpt only where it lies within reach of the old surface and fades out beyond.

use sf_sculpt::{
    BoxFrame, Brush, CarryReach, Frame, Layer, Skin, StretchMode, carry_between, evaluate,
    remesh_between,
};

#[test]
fn the_share_of_a_place_follows_the_smooth_step_between_near_and_far() {
    let r = CarryReach {
        near: 1.0,
        far: 3.0,
    };
    assert_eq!(r.share(0.0), 1.0);
    assert_eq!(r.share(1.0), 1.0);
    // halfway: the smooth step 3t^2 - 2t^3 is one half at t = 1/2
    assert!((r.share(2.0) - 0.5).abs() < 1e-12);
    // a quarter of the way: 1 - (3/16 - 2/64) = 1 - 0.15625
    assert!((r.share(1.5) - (1.0 - (3.0 * 0.0625 - 2.0 * 0.015625))).abs() < 1e-12);
    assert_eq!(r.share(3.0), 0.0);
    assert_eq!(r.share(100.0), 0.0);
    let mut last = 1.0;
    for k in 0..=40 {
        let s = r.share(f64::from(k) * 0.1);
        assert!(s <= last + 1e-12, "{k}: {s} after {last}");
        last = s;
    }
}

fn bumped(frame: &BoxFrame, old: &Skin) -> Layer {
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        old,
        frame,
        Brush {
            centre: [20.0, 20.0, 10.0],
            radius: 10.0,
            depth: 3.0,
        },
    );
    layer
}

#[test]
fn on_the_same_surface_a_carry_is_the_remesh() {
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let old = Skin::on_box(8);
    let layer = bumped(&frame, &old);
    let new = Skin::on_box(16);
    let reach = CarryReach {
        near: 1e-6,
        far: 2e-6,
    };
    let carried = carry_between(
        &old,
        &frame,
        std::slice::from_ref(&layer),
        &new,
        &frame,
        reach,
    );
    let remeshed = remesh_between(&old, &frame, std::slice::from_ref(&layer), &new, &frame);
    let (a, b) = (
        evaluate(&new, &frame, &carried),
        evaluate(&new, &frame, &remeshed),
    );
    for (p, q) in a.iter().zip(&b) {
        assert!(
            (0..3).all(|i| (p[i] - q[i]).abs() < 1e-9),
            "{p:?} against {q:?}"
        );
    }
    // the stroke is kept where it lies on the surface: the same place in the world
    assert_eq!(carried[0].strokes().len(), 1);
    let c = carried[0].strokes()[0].centre;
    let at = frame.at(c);
    assert!(
        (0..3).all(|i| (at[i] - [20.0, 20.0, 10.0][i]).abs() < 1e-9),
        "{at:?}"
    );
}

#[test]
fn a_taller_body_has_a_flat_new_top_and_loses_the_stroke_that_is_no_longer_on_its_surface() {
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let old = Skin::on_box(8);
    let layer = bumped(&frame, &old);
    // the same footprint, 15 mm taller: the old top is inside now
    let taller = BoxFrame::new(40.0, 40.0, 25.0);
    let new = Skin::on_box(10);
    let reach = CarryReach {
        near: 1.0,
        far: 3.0,
    };
    let carried = carry_between(
        &old,
        &frame,
        std::slice::from_ref(&layer),
        &new,
        &taller,
        reach,
    );
    let pts = evaluate(&new, &taller, &carried);
    for (k, a) in new.anchors.iter().enumerate() {
        let bare = new.point(&taller, *a);
        let d: f64 = (0..3)
            .map(|i| (pts[k][i] - bare[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        // the new top is 15 mm from the old one: nothing of the bump came up to it
        if (bare[2] - 25.0).abs() < 1e-9 {
            assert!(d < 1e-12, "{a:?} on the new top was moved by {d}");
        }
    }
    assert!(
        carried[0].strokes().is_empty(),
        "the stroke is 15 mm from the surface"
    );
}

#[test]
fn a_place_in_the_fade_takes_the_share_of_the_old_offset_that_its_distance_gives() {
    let frame = BoxFrame::new(40.0, 40.0, 10.0);
    let old = Skin::on_box(8);
    let layer = bumped(&frame, &old);
    let old_pts = evaluate(&old, &frame, std::slice::from_ref(&layer));
    let lift = old_pts[old.number_of([4, 4, 8]).unwrap() as usize][2] - 10.0;
    assert!(
        (lift - 3.0).abs() < 1e-9,
        "the middle of the top is lifted by the depth: {lift}"
    );
    // 2 mm taller: the new top is 2 mm from the old one, halfway through the fade
    let taller = BoxFrame::new(40.0, 40.0, 12.0);
    let reach = CarryReach {
        near: 1.0,
        far: 3.0,
    };
    let carried = carry_between(
        &old,
        &frame,
        std::slice::from_ref(&layer),
        &old,
        &taller,
        reach,
    );
    let pts = evaluate(&old, &taller, &carried);
    let k = old.number_of([4, 4, 8]).unwrap() as usize;
    assert!(
        (pts[k][2] - (12.0 + 0.5 * 3.0)).abs() < 1e-9,
        "{}",
        pts[k][2]
    );
}
