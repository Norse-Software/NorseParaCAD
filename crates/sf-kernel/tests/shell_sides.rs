#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Shells on either side of the surface and with a wall of their own on some faces, measured
//! against the volumes the box formulas give.

use sf_kernel::{Shape, ShellSide};

fn near(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-6 * want.abs().max(1.0)
}

/// 40 x 30 x 20 box on the origin.
fn block() -> Shape {
    sf_kernel::init();
    sf_kernel::box_shape(40.0, 30.0, 20.0, [0.0; 3], false).unwrap()
}

/// The face whose centre is at this coordinate on this axis.
fn face_at(b: &Shape, axis: usize, at: f64) -> usize {
    b.faces()
        .unwrap()
        .iter()
        .position(|f| (f.centre().unwrap()[axis] - at).abs() < 1e-9)
        .expect("a face there")
}

fn volume(s: &Shape) -> f64 {
    s.properties().unwrap().volume
}

#[test]
fn inward_keeps_the_outside_and_outward_keeps_the_inside() {
    let b = block();
    let top = face_at(&b, 2, 20.0);
    let inward = sf_kernel::shell_sided(&b, &[top], 2.0, ShellSide::Inward, &[], 0.0).unwrap();
    assert!(
        near(volume(&inward), 24000.0 - 36.0 * 26.0 * 18.0),
        "{}",
        volume(&inward)
    );
    let bb = inward.bounding_box().unwrap().unwrap();
    assert!((bb.max[0] - 40.0).abs() < 1e-6 && bb.min[0].abs() < 1e-6);

    // outward: a wall 2 thick round a cavity that is the original box; open at the top
    let outward = sf_kernel::shell_sided(&b, &[top], 2.0, ShellSide::Outward, &[], 0.0).unwrap();
    // the grown box (44 x 34, from z = -2 up to the open top at z = 20) less the old one
    let want = 44.0 * 34.0 * 22.0 - 24000.0;
    assert!(
        near(volume(&outward), want),
        "{} vs {want}",
        volume(&outward)
    );
    let bb = outward.bounding_box().unwrap().unwrap();
    assert!(
        (bb.min[0] + 2.0).abs() < 1e-6 && (bb.max[0] - 42.0).abs() < 1e-6,
        "{bb:?}"
    );
}

#[test]
fn a_wall_centred_on_the_surface_has_half_inside_and_half_outside() {
    let b = block();
    let top = face_at(&b, 2, 20.0);
    let both = sf_kernel::shell_sided(&b, &[top], 4.0, ShellSide::Both, &[], 0.0).unwrap();
    // outside box 44 x 34 x 24 (from z = -2) and inside 36 x 26 x 22 (from z = 2), top open at
    // z = 20 for the inside part and the wall continuing to 20 on the outer part
    let outer = 44.0 * 34.0 * 22.0; // z from -2 to 20
    let inner = 36.0 * 26.0 * 18.0; // z from 2 to 20
    assert!(
        near(volume(&both), outer - inner),
        "{} vs {}",
        volume(&both),
        outer - inner
    );
    assert_eq!(both.properties().unwrap().solids, 1);
}

#[test]
fn a_face_with_a_wall_of_its_own_gets_that_thickness() {
    let b = block();
    let top = face_at(&b, 2, 20.0);
    let bottom = face_at(&b, 2, 0.0);
    let s = sf_kernel::shell_sided(&b, &[top], 2.0, ShellSide::Inward, &[bottom], 5.0).unwrap();
    // inside: 36 x 26 from z = 5 to 20
    let want = 24000.0 - 36.0 * 26.0 * 15.0;
    assert!(near(volume(&s), want), "{} vs {want}", volume(&s));
}
