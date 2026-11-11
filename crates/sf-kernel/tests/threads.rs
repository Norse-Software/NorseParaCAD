#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A thread ridge, checked against the formula for a profile carried round a screw: the volume
//! swept in a turn is the area of the profile times the distance its centre of area goes round
//! (Pappus), because the part of the motion along the axis stays in the profile's own plane.

use std::f64::consts::PI;

use sf_kernel::{BoolOp, Shape, boolean, cylinder, thread_ridge};

fn volume(s: &Shape) -> f64 {
    s.properties().unwrap().volume
}

/// The integral of r over the trapezoid, found by a sum of thin slices (nothing shared with the
/// kernel).
fn first_moment(r_in: f64, r_out: f64, w_in: f64, w_out: f64) -> (f64, f64) {
    let n = 100_000;
    let (mut area, mut moment) = (0.0, 0.0);
    for i in 0..n {
        let r = r_in + (r_out - r_in) * (f64::from(i) + 0.5) / f64::from(n);
        let w = w_in + (w_out - w_in) * (r - r_in) / (r_out - r_in);
        let dr = (r_out - r_in) / f64::from(n);
        area += w * dr;
        moment += r * w * dr;
    }
    (area, moment)
}

/// The ridge of M10 x 1.5 on the basic profile: crest P/8 wide at the major diameter, the root
/// flat P/4 wide at the minor diameter 1.0825 P below it.
fn m10() -> (f64, f64, f64, f64, f64) {
    let (d, p) = (10.0, 1.5);
    let r_in = (d - 1.0825 * p) / 2.0;
    (r_in, d / 2.0, 0.75 * p, p / 8.0, p)
}

#[test]
fn five_turns_of_a_ridge_hold_five_times_the_volume_a_turn_sweeps() {
    sf_kernel::init();
    let (r_in, r_out, w_in, w_out, p) = m10();
    let ridge = thread_ridge(r_in, r_out, w_in, w_out, p, 8.0 * p).unwrap();
    // five pitches of it, between two planes square to the axis
    let block = cylinder(r_out + 1.0, 5.0 * p, [0.0, 0.0, p], [0.0, 0.0, 1.0]).unwrap();
    let cut = boolean(&ridge, &block, BoolOp::Intersect).unwrap();
    let (area, moment) = first_moment(r_in, r_out, w_in, w_out);
    let want = 5.0 * 2.0 * PI * moment;
    let got = volume(&cut);
    assert!(
        (got - want).abs() < 2e-3 * want,
        "{got} against {want} (area {area})"
    );
}

#[test]
fn a_bolt_is_the_core_and_the_ridge_and_a_nut_hole_the_core_less_the_ridge() {
    sf_kernel::init();
    let (r_in, r_out, w_in, w_out, p) = m10();
    // the ridge starts a little inside the core so that the two are one solid
    let ridge = thread_ridge(
        r_in - 0.1,
        r_out,
        w_in + 2.0 * 0.1 * (PI / 6.0).tan(),
        w_out,
        p,
        8.0 * p,
    )
    .unwrap();
    let core = cylinder(r_in, 5.0 * p, [0.0, 0.0, p], [0.0, 0.0, 1.0]).unwrap();
    let block = cylinder(r_out + 1.0, 5.0 * p, [0.0, 0.0, p], [0.0, 0.0, 1.0]).unwrap();
    let ridge = boolean(&ridge, &block, BoolOp::Intersect).unwrap();
    let bolt = boolean(&core, &ridge, BoolOp::Join).unwrap();
    let (_, moment) = first_moment(r_in, r_out, w_in, w_out);
    let want = PI * r_in * r_in * 5.0 * p + 5.0 * 2.0 * PI * moment;
    assert!(
        (volume(&bolt) - want).abs() < 3e-3 * want,
        "{} against {want}",
        volume(&bolt)
    );
    // the nut: a block with the ridge taken out of a hole of the minor diameter
    let nut_block = cylinder(r_out + 3.0, 5.0 * p, [0.0, 0.0, p], [0.0, 0.0, 1.0]).unwrap();
    let hole = cylinder(r_in, 5.0 * p, [0.0, 0.0, p], [0.0, 0.0, 1.0]).unwrap();
    let nut = boolean(&nut_block, &hole, BoolOp::Cut).unwrap();
    let nut = boolean(&nut, &ridge, BoolOp::Cut).unwrap();
    let want =
        PI * (r_out + 3.0).powi(2) * 5.0 * p - PI * r_in * r_in * 5.0 * p - 5.0 * 2.0 * PI * moment;
    assert!(
        (volume(&nut) - want).abs() < 3e-3 * want,
        "{} against {want}",
        volume(&nut)
    );
}

#[test]
fn a_thread_with_nothing_to_sweep_is_refused() {
    sf_kernel::init();
    assert!(
        thread_ridge(4.0, 3.0, 1.0, 0.2, 1.5, 10.0).is_err(),
        "outer below inner"
    );
    assert!(
        thread_ridge(4.0, 5.0, 1.0, 0.2, 0.0, 10.0).is_err(),
        "no pitch"
    );
    assert!(
        thread_ridge(4.0, 5.0, 1.0, 0.2, 1.5, 0.0).is_err(),
        "no length"
    );
}
