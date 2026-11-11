#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bending a body whose cross-section changes through the bend zone (a taper), against the
//! volume worked out here: by Pappus with a changing section, the bent zone holds the integral of
//! (area of the section) x (distance of its centroid from the bend axis) over the angle. The
//! integrals are done here by the midpoint rule with many steps, not by the kernel's own rule.

use std::f64::consts::PI;

use sf_kernel::surface::{BendFrame, bend_body};
use sf_kernel::{BoolOp, Shape, box_shape, cylinder, polyline_wire};

/// A bar 100 long along x, standing on z = 0, `width(x)` wide (centred on y = 0) and
/// `height(x)` high, both changing linearly: a ruled loft of its two end rectangles.
fn taper(w0: f64, w1: f64, h0: f64, h1: f64) -> Shape {
    sf_kernel::init();
    let rect = |x: f64, w: f64, h: f64| {
        polyline_wire(
            &[
                [x, -w / 2.0, 0.0],
                [x, w / 2.0, 0.0],
                [x, w / 2.0, h],
                [x, -w / 2.0, h],
            ],
            true,
        )
        .unwrap()
    };
    let (a, b) = (rect(0.0, w0, h0), rect(100.0, w1, h1));
    sf_kernel::loft(&[&a, &b], true, true).unwrap()
}

fn integral(f: impl Fn(f64) -> f64, from: f64, to: f64) -> f64 {
    let n = 20000;
    let h = (to - from) / n as f64;
    (0..n).map(|i| f(from + (i as f64 + 0.5) * h)).sum::<f64>() * h
}

/// A frame for the line x = 50 across the bar (along y), the neutral plane at height `z`.
fn frame(z: f64) -> BendFrame {
    BendFrame {
        origin: [50.0, 0.0, z],
        line: [0.0, 1.0, 0.0],
        across: [1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
    }
}

/// The volume of the bar bent about x = 50 with the neutral plane at height `z0`: the straight
/// parts as they were, the zone (x from 50 to 50 + radius x angle) by Pappus about the axis at
/// height z0 + radius.
fn bent_volume(
    width: impl Fn(f64) -> f64,
    height: impl Fn(f64) -> f64,
    z0: f64,
    r: f64,
    a: f64,
) -> f64 {
    let area = |x: f64| width(x) * height(x);
    let end = 50.0 + r * a;
    let straight = integral(area, 0.0, 50.0) + integral(area, end, 100.0);
    // the section at x = 50 + s is turned to the angle s / r; its centroid sits height / 2 up,
    // r + z0 - height / 2 from the axis
    let zone = integral(
        |th| area(50.0 + r * th) * (r + z0 - height(50.0 + r * th) / 2.0),
        0.0,
        a,
    );
    straight + zone
}

/// A bar narrowing from 20 to 10 wide, 10 high all along, bent 90 degrees with radius 20 about its
/// middle plane (z = 5): the centroids sit on the neutral plane, so the volume stays that of the
/// straight bar, 10 x (20 + 10) / 2 x 100 = 15000. About its bottom face it shrinks by Pappus.
#[test]
fn a_bar_narrowing_through_the_bend_zone_bends_by_pappus() {
    let bar = taper(20.0, 10.0, 10.0, 10.0);
    let width = |x: f64| 20.0 - 0.1 * x;
    let height = |_: f64| 10.0;
    let a = PI / 2.0;
    let mid = bend_body(&bar, &frame(5.0), 20.0, a).expect("bent about the middle");
    let v = mid.properties().unwrap().volume;
    assert!((v - 15000.0).abs() < 1e-4 * 15000.0, "{v}");
    let low = bend_body(&bar, &frame(0.0), 20.0, a).expect("bent about the bottom");
    let v = low.properties().unwrap().volume;
    let want = bent_volume(width, height, 0.0, 20.0, a);
    assert!((v - want).abs() < 1e-4 * want, "{v} {want}");
    assert!(v < 15000.0 - 100.0, "{v}");
    // the leg past the zone (100 - 50 - 20 pi / 2 long) stands up from the top of the arc
    let bb = low.bounding_box().unwrap().unwrap();
    let leg = 50.0 - 20.0 * a;
    assert!((bb.max[2] - (20.0 + leg)).abs() < 1e-3, "{bb:?}");
    // the narrow end stays 10 wide, the wide end 20
    assert!(
        (bb.max[1] - 10.0).abs() < 1e-3 && (bb.min[1] + 10.0).abs() < 1e-3,
        "{bb:?}"
    );
    // a different angle and radius give their own volume
    let v = bend_body(&bar, &frame(0.0), 15.0, PI / 3.0)
        .unwrap()
        .properties()
        .unwrap()
        .volume;
    let want = bent_volume(width, height, 0.0, 15.0, PI / 3.0);
    assert!((v - want).abs() < 1e-4 * want, "{v} {want}");
}

/// A bar getting thinner (10 to 5 high) bent about its bottom face: the centroid moves towards the
/// axis's far side as the section thins, so the distance from the axis changes along the zone.
#[test]
fn a_bar_thinning_through_the_bend_zone_bends_by_pappus() {
    let bar = taper(20.0, 20.0, 10.0, 5.0);
    let width = |_: f64| 20.0;
    let height = |x: f64| 10.0 - 0.05 * x;
    for (r, a) in [(20.0, PI / 2.0), (12.0, 2.0 * PI / 3.0)] {
        let bent = bend_body(&bar, &frame(0.0), r, a).expect("bent");
        let v = bent.properties().unwrap().volume;
        let want = bent_volume(width, height, 0.0, r, a);
        assert!((v - want).abs() < 1e-4 * want, "{r} {a}: {v} {want}");
    }
    // bent the other way (the axis below the bar): the centroid is r + height / 2 from it
    let down = BendFrame {
        up: [0.0, 0.0, -1.0],
        ..frame(0.0)
    };
    let v = bend_body(&bar, &down, 20.0, PI / 2.0)
        .unwrap()
        .properties()
        .unwrap()
        .volume;
    let area = |x: f64| width(x) * height(x);
    let end = 50.0 + 20.0 * PI / 2.0;
    let want = integral(area, 0.0, 50.0)
        + integral(area, end, 100.0)
        + integral(
            |th| area(50.0 + 20.0 * th) * (20.0 + height(50.0 + 20.0 * th) / 2.0),
            0.0,
            PI / 2.0,
        );
    assert!((v - want).abs() < 1e-4 * want, "{v} {want}");
}

/// A taper with a hole or a step in the zone is still refused: the section is not one smooth
/// outline there. A radius smaller than the thick end is refused too.
#[test]
fn a_taper_with_a_hole_or_a_step_in_the_zone_is_refused() {
    let bar = taper(20.0, 10.0, 10.0, 10.0);
    let hole = cylinder(2.0, 20.0, [60.0, 0.0, -5.0], [0.0, 0.0, 1.0]).unwrap();
    let holed = sf_kernel::combine(&bar, &hole, BoolOp::Cut).unwrap();
    let e = bend_body(&holed, &frame(0.0), 20.0, PI / 2.0).unwrap_err();
    assert!(e.0.contains("same cross-section"), "{e}");
    // a block standing on the bar from x = 60 on: the section jumps there
    let block = box_shape(40.0, 6.0, 4.0, [60.0, -3.0, 10.0], false).unwrap();
    let stepped = sf_kernel::combine(&bar, &block, BoolOp::Join).unwrap();
    let e = bend_body(&stepped, &frame(0.0), 20.0, PI / 2.0).unwrap_err();
    assert!(e.0.contains("same cross-section"), "{e}");
    // a full-width step up at x = 60 (the faces merge, so every section is one rectangle with
    // four sides): only the volume between the sections shows it
    let plate = box_shape(100.0, 20.0, 10.0, [0.0, -10.0, 0.0], false).unwrap();
    let riser = box_shape(40.0, 20.0, 4.0, [60.0, -10.0, 10.0], false).unwrap();
    let stepped = sf_kernel::combine(&plate, &riser, BoolOp::Join).unwrap();
    let e = bend_body(&stepped, &frame(0.0), 20.0, PI / 2.0).unwrap_err();
    assert!(e.0.contains("same cross-section"), "{e}");
    // a radius that puts the axis inside the thinning bar (7.5 thick at the line)
    let thin = taper(20.0, 20.0, 10.0, 5.0);
    let e = bend_body(&thin, &frame(0.0), 6.0, PI / 2.0).unwrap_err();
    assert!(e.0.contains("larger radius"), "{e}");
}
